"""Render selected revisions in isolated source copies. Python 3.11+, Rust and ffmpeg."""
import argparse, hashlib, os, shutil, subprocess
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
CACHE = ROOT / 'build' / 'previews'

def patch(path, old, new):
    source = path.read_text()
    if source.count(old) != 1:
        raise ValueError(f"Preview adapter needs updating in {path}: {old[:64]}")
    path.write_text(source.replace(old, new))

def prepare(rev):
    tree = CACHE / ('src' if rev == 'work' else subprocess.check_output(['git','rev-parse','--verify',rev+'^{commit}'],cwd=ROOT,text=True).strip())
    # Keep a warm build for repeated camera and scene reviews.
    digest = hashlib.sha256(tree.name.encode())
    sources = [HERE/'render.py', HERE/'stage.rs', HERE/'record.rs']
    if rev == 'work':
        sources += [ROOT/'Cargo.toml', ROOT/'Cargo.lock']
        for folder in ('crates','data','assets'):
            sources += sorted(p for p in (ROOT/folder).rglob('*') if p.is_file())
    for p in sources:
        digest.update(str(p.relative_to(ROOT)).encode())
        digest.update(p.read_bytes())
    stamp = CACHE/'prepared'
    if stamp.exists() and stamp.read_text() == digest.hexdigest() and (tree/'crates/server/src/lib.rs').exists():
        return tree
    tree.mkdir(parents=True, exist_ok=True)
    stamp.write_text('')
    (tree/"build").mkdir(exist_ok=True)
    if not (tree/"build/pack").is_symlink():
        (tree/"build/pack").symlink_to(ROOT/"build/pack")
    if rev == 'work':
        for name in ('crates','data','assets'):
            shutil.copytree(ROOT/name,tree/name,dirs_exist_ok=True)
        for name in ('Cargo.toml','Cargo.lock'):
            shutil.copy(ROOT/name,tree/name)
    else:
        archive = subprocess.check_output(['git','archive',rev,'crates','data','assets','Cargo.toml','Cargo.lock'],cwd=ROOT)
        subprocess.run(['tar','xf','-','-C',tree],input=archive,check=True)
    # Cargo fingerprints path dependencies by timestamp even across different source roots.
    for file in (tree/"crates").rglob("*.rs"):
        file.touch()
    # No riding slot exists yet. This fixture only demonstrates the spell art.
    skills = tree/'data/skills.toml'
    if 'weapon = 50000\n' in skills.read_text():
        patch(skills,'weapon = 50000\n','weapon = 0\n')
    client = tree/'crates/client/src'
    server = tree/'crates/server/src'
    with (client.parent/'Cargo.toml').open('a') as f:
        f.write('\n[dev-dependencies]\nserver = { path = "../server" }\n')
    (server/'lib.rs').write_text('mod db; mod npc; mod world; pub use world::Stage;\n')
    world = server/'world.rs'
    patch(world, 'self.epoch_ms + self.start.elapsed().as_secs_f64() * 1000.0','self.epoch_ms')
    patch(world,'for npc in npc::from_data() {','for npc in [] as [Npc; 0] {')
    patch(world,'if !self.maps.contains_key(&id) {','''self.maps.entry(id).or_insert_with(|| Some(Map {
            width: 1024, height: 1024, blocked: vec![false; 1024*1024], exits: &[],
            altitude: vec![0; 1024*1024], water: vec![false; 1024*1024], region: vec![0; 1024*1024],
        }));
        if !self.maps.contains_key(&id) {''')
    fight = server/'world/fight.rs'
    for anchor, condition, kind in [
        ('st.cool(skill_id, now + cooldown);', 'id == 1 && (is_xp || matches!(skill_id, ELEMENTARY_FLY | FLY))', 'skill_id'),
        ('None => self.spell_targets(&sp, s, rank, now),\n        };', 'by == 1 && !targets.is_empty()', 'sp.id'),
    ]:
        patch(fight, anchor, anchor + f'\n        if {condition} {{ super::IMPACTS.with(|q| q.borrow_mut().push({kind})); }}')
    with world.open('a') as f:
        f.write((HERE/'stage.rs').read_text())
    path = client/'world.rs'
    patch(path,'impl World {','''impl World {
    pub fn stage() -> Self {
        Self { id: MapId::by_key("phoenix_castle").unwrap(), width:128, height:128,
            blocked:vec![false;16384], surface:vec![0;16384], altitude:vec![0;16384],
            ground:vec![0;16384], region:vec![1;16384], tile_px:256., tile_origin:Vec2::ZERO, tiles_w:0,
            tiles_h:0, tiles:vec![], sprites:vec![], effects:vec![], portals:vec![] }
    }
    ''')
    main = client/'main.rs'
    patch(client/"gfx.rs","wgpu::LoadOp::Clear(wgpu::Color::BLACK)\n", "wgpu::LoadOp::Clear(wgpu::Color { r:0.018, g:0.025, b:0.04, a:1. })\n")
    patch(main,'let world = World::load(&vfs, map)?;', 'let world = World::stage();')
    patch(main,'let minimap = Some(bake_minimap(&vfs, &world));','let minimap = None;')
    patch(main,'let cell = world.nearest_walkable(IVec2::from_array(saved.cell));','let cell = IVec2::splat(64);')
    patch(main,'self.hear_server(now);','self.advance_peers(now);')
    with main.open('a') as f:
        shake = "camera.origin.y = mid.y - 288./scale - g.shake;" if 'shake: f32' in main.read_text() else ''
        f.write((HERE/'record.rs').read_text().replace('/*SHAKE*/',shake))
    patch(client/'sound.rs','let Some(sink) = &self.sink else { return };\n        let key = path.to_ascii_lowercase();',
          'crate::SOUNDS.with(|q| q.borrow_mut().push(path.to_string()));\n        let Some(sink) = &self.sink else { return };\n        let key = path.to_ascii_lowercase();')
    path = client/'online.rs'
    patch(path,'        for p in &mut self.online.peers {\n            p.numbers.retain',
          '    }\n    pub(crate) fn advance_peers(&mut self, now: f64) {\n        for p in &mut self.online.peers {\n            p.numbers.retain')
    patch(path,'fn apply(&mut self, msg: Down','pub(crate) fn apply(&mut self, msg: Down')
    patch(path,'let _ = net::send(&mut self.stream, &msg).and_then(|()| self.stream.flush());',
          'crate::INPUT.with(|q| q.borrow_mut().push(msg));')
    stamp.write_text(digest.hexdigest())
    return tree

def run(rev, out, keys):
    tree = prepare(rev)
    out.mkdir(parents=True,exist_ok=True)
    env = dict(os.environ, CARGO_TARGET_DIR=str(CACHE/'target'), PREVIEW_DIR=str(out),
               PREVIEW_KEYS=','.join(keys))
    subprocess.run(['cargo','test','--offline','-p','client','record_previews','--','--nocapture'],
                   cwd=tree,env=env,check=True)

if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--rev',default='work')
    parser.add_argument('--against',help='render this baseline too and build a review gallery')
    parser.add_argument('--out' ,type=Path,required=True)
    parser.add_argument('keys',nargs='*')
    args = parser.parse_args()
    out = args.out.resolve()
    if args.against:
        import sys
        sys.dont_write_bytecode = True
        import compare
        run(args.against,out/'before',args.keys)
        run(args.rev,out/'current',args.keys)
        for key in args.keys or sorted(p.stem for p in (out/'current').glob('*.mp4')):
            if (out/'before'/f'{key}.mp4').exists():
                compare.compare(out,key,args.against,args.rev)
        compare.gallery(out)
    else:
        run(args.rev,out,args.keys)
