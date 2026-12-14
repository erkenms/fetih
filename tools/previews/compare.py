"""Pair recordings on the input clock, preserving every source frame."""
import argparse
import json
import re
import subprocess
import tomllib
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
SKILLS = tomllib.loads((ROOT/'data/skills.toml').read_text())
CLASSES = tomllib.loads((ROOT/'data/classes.toml').read_text())
INPUT = 12
FPS = 30

def events(folder, key):
    log = (folder/f'{key}.txt').read_text()
    hits = [int(n) for n in re.findall(r'^(\d+) < (?:MonsterHurt|Struck) ', log, re.M)]
    impacts = {int(n) for n in re.findall(r'^(\d+) (?:impact |< (?:Countered |Dodged |Miss |Revived\(|Shackled |SkillImpact .*impact: Heal\())', log, re.M)}
    # Older captures reported restored HP only through the following vitals update.
    if key in {'advanced_cure','cure','healing_rain','nectar','spirit_healing'} and not impacts:
        hp = [(int(n),int(v)) for n,v in re.findall(r'^(\d+) < Vitals \{ hp: (\d+)',log,re.M)]
        impacts.update(n for (_,before),(n,after) in zip(hp,hp[1:]) if after>before)
    return hits, sorted(impacts.difference(hits)), bool(re.search(r'> (Cast|Swing) ',log))

def title(key):
    return key.replace('_',' ').title()

def frames(path):
    return int(subprocess.check_output(['ffprobe','-v','error','-select_streams','v:0',
               '-show_entries','stream=nb_frames','-of','csv=p=0',path]))

def verify(root):
    current = root/'current'
    keys = {p.stem for p in current.glob('*.mp4')}
    missing = SKILLS.keys() - keys
    if missing:
        raise ValueError(f'Missing skill scenes: {sorted(missing)}')
    outcomes = {
        'roar': ('impact: Roar', 1), 'compassion': ('impact: Cleanse', 1),
        'tranquility': ('impact: Cleanse', 1), 'counter_kill': ('< Struck { id: 2', 1),
        'archer_bane': ('impact: DispelFly', 1), 'toxic_fog': ('poison: true', 6),
        'krakens_revenge': ('impact: Mark', 5), 'blackbeards_rage': ('< MonsterHurt', 5),
        'gale_bomb': ('impact: Displace', 3),
        **{k: ('impact: Heal(', 2) for k in ('healing_rain','nectar')},
        **{k: ('< SpellEffect { id: 2', 1) for k in ('revive','restore','pray')},
    }
    for key in sorted(keys):
        if key in SKILLS:
            levels = descriptions(current,key)
            if [r['rank'] for r in levels] != list(range(SKILLS[key].get('levels',1))) or any(
                    not r['text'].strip() or re.search(r'[{}]',r['text']) for r in levels):
                raise ValueError(f'{key}: incomplete rank descriptions')
        if key in outcomes:
            event, count = outcomes[key]
            if (current/f'{key}.txt').read_text().count(event) < count:
                raise ValueError(f'{key}: expected at least {count} occurrences of {event}')
        name = f'{key}.mp4'
        total = frames(current/name)
        paired = (root/'compare'/name).exists()
        if paired and any(frames(root/d/name) != total for d in ('before','compare','slow')):
            raise ValueError(f'{key}: comparison lengths differ')
        for folder in ([current,root/'before'] if paired else [current]):
            hits, impacts, _ = events(folder,key)
            if folder == current and key in SKILLS and not (hits or impacts):
                raise ValueError(f'{key}: no hit or impact')
            if any(n < 0 or n >= total for n in hits + impacts):
                raise ValueError(f'{key}: marker outside recording')
    print(f'Checked {len(keys)} scenes covering {len(SKILLS)} skills')

def compare(root, key, left, right):
    paths = [root/side for side in ('before','current')]
    files = [p/f'{key}.mp4' for p in paths]
    counts = [frames(f) for f in files]
    if len(set(counts)) != 1:
        raise ValueError(f'{key} duration mismatch, render both with the same fixture')
    total = counts[0]
    tracks = [events(p,key) for p in paths]
    font = ROOT/'build/pack/files/fonts/AlegreyaSC-Bold.ttf'
    big, small = [ImageFont.truetype(str(font),s) for s in (32,22)]
    dest = root/'compare'
    dest.mkdir(exist_ok=True)
    cmd = ['ffmpeg','-loglevel','error','-y','-i',files[0],'-i',files[1],
           '-f','rawvideo','-pix_fmt','rgb24','-s','1536x110','-r','30','-i','-',
           '-filter_complex','[0:v][1:v]hstack,drawbox=x=767:y=0:w=2:h=ih:c=0x455167:t=fill[p];'
                             '[2:v]format=yuv420p[h];[h][p]vstack[v]',
           '-map','[v]','-map','1:a?','-c:a','copy','-r','30','-c:v','libx264','-threads','4','-preset','veryfast',
           '-crf','16','-pix_fmt','yuv420p','-movflags','+faststart',dest/f'{key}.mp4']
    with subprocess.Popen(cmd,stdin=subprocess.PIPE) as proc:
        for frame in range(total):
            img = Image.new('RGB',(1536,110),'#0e1420')
            d = ImageDraw.Draw(img)
            d.text((26,6),title(key),font=big,fill='white')
            d.text((768,10),f'{round((frame-INPUT)*1000/FPS):+d} ms',anchor='mt',font=big,fill='white')
            d.text((1510,13),f'frame {frame-INPUT:+d}',anchor='rt',font=small,fill='#cbd5e1')
            for i,(hits,impacts,attempt) in enumerate(tracks):
                x = 768*i+26
                color = ['#efbc7f','#72dbca'][i]
                d.text((x,49),['Before   /   '+left,'After   /   '+right][i],font=small,fill=color)
                past = [h for h in (hits or impacts) if h<=frame]
                label = f'{len(past)} hits' if len(past)!=1 else '1 hit'
                if not hits and impacts:
                    label = f'{len(past)} impact' + ('s' if len(past)!=1 else '')
                if past: label += f'    /    last +{round((past[-1]-INPUT)*1000/FPS)} ms'
                if not attempt and not (hits or impacts): label = 'No cast or swing'
                d.text((x+716,54),label,anchor='rt',font=small,fill='white' if frame in hits or frame in impacts else '#abb8cb')
                pos = lambda n: x+round(716*n/(total-1))
                d.line((x,91,x+716,91),'#39465a',4)
                d.line((x,91,pos(frame),91),color,4)
                for h in impacts:
                    d.rectangle((pos(h)-2,84,pos(h)+2,98),'#8bbaff')
                for h in hits:
                    d.rectangle((pos(h)-2,84,pos(h)+2,98),color)
                d.ellipse((pos(frame)-6,85,pos(frame)+6,97),'white')
            proc.stdin.write(img.tobytes())
        proc.stdin.close()
        if proc.wait(): raise RuntimeError(key)
    # Keep normal timestamps for playback at 1× even on browsers that throttle 4× video.
    slow = root/'slow'
    slow.mkdir(exist_ok=True)
    subprocess.run(['ffmpeg','-loglevel','error','-y','-itsscale','4','-i',dest/f'{key}.mp4',
                    '-an','-c','copy','-movflags','+faststart',slow/f'{key}.mp4'],check=True)
    print('Compared',key,flush=True)

def descriptions(folder, key):
    path = folder/f'{key}.levels'
    if not path.exists():
        return []
    rows = []
    for line in path.read_text().splitlines():
        rank, hero, xp, text = line.split('\t',3)
        rows.append(dict(rank=int(rank),hero=int(hero),xp=int(xp),text=text))
    return rows

def gallery(root):
    items = []
    for path in sorted((root/'current').glob('*.mp4')):
        key = path.stem
        skill_key = "archer_bane" if key == "archer_bane_miss" else key
        meta = SKILLS.get(skill_key,{})
        label = 'Combat' if not meta else 'XP' if meta.get('tab')=='xp' else 'Passive' if meta.get('sort') in [26,55,58,59,70,73,75] else 'Active'
        hits, impacts, _ = events(root/'current',key)
        classes = [name.title() for name, data in CLASSES.items() if skill_key in data['learns']]
        paired = (root/'compare'/path.name).exists()
        old_hits, old_impacts, _ = events(root/'before',key) if paired else ([], [], False)
        items.append(dict(classes=classes,levels=descriptions(root/'current',key),
                          oldLevels=descriptions(root/'before',key) if paired else [],
                          impacts=impacts,oldHits=old_hits,oldImpacts=old_impacts,
                          key=key,title=title(key),name=meta.get('name',''),group=label,hits=hits,
                          shake=meta.get('shake'),
                          compare=paired,normal=(root/'slow'/path.name).exists()))
    page = (HERE/'index.html').read_text().replace('/*CATALOG*/',json.dumps(items,ensure_ascii=False))
    (root/'index.html').write_text(page)

if __name__=='__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('root',type=Path)
    parser.add_argument('--left',default='baseline')
    parser.add_argument('--right',default='current')
    parser.add_argument('--verify',action='store_true',help='validate the full gallery and exit')
    parser.add_argument('--index-only',action='store_true')
    parser.add_argument('keys',nargs='*')
    args=parser.parse_intermixed_args()
    if args.verify:
        verify(args.root)
        raise SystemExit
    if not args.index_only:
        for key in args.keys or sorted(p.stem for p in (args.root/'before').glob('*.mp4')):
            compare(args.root,key,args.left,args.right)
    gallery(args.root)
