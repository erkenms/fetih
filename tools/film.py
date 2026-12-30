"""Films scenes of the game: `python3 tools/film.py NAME...` makes build/Reels/Films/NAME.mp4 from tools/films/NAME.txt.

It builds a copy of the client with `film.rs` in it; the game itself stays as it is. No server, no
database: a scene plays the same each time, so its original and new graphics match to the pixel.

A scene file, times in seconds, cells X,Y:
  #! size 1080x1920 | music TRACK START | old [right] T:SHARE T:SHARE… (the original graphics keep that share of the width, left or right of a line) | then NAME (cut to that scene) | sound T PATH GAIN
  map KEY X,Y | length S | lag MS (how softly the camera follows) | npcs [but KEY...]
  actor NAME X,Y FACING LOOK [sit] | me CLASS X,Y FACING LOOK (needed to cast) | mob KIND X,Y FACING
    LOOK: body= armor= head= hair= right= left= mount=
  guards (those at their posts) | bite DAMAGE | slots ITEM… | hud [PERCENT] (the whole interface, not names alone; the hero is `me`) | stall NUMBER NAME LOOK : WORDS (a seller on that booth) | bag SILVER ITEM[xAMOUNT]...
  cam T CELL|NAME ZOOM [DX,DY]
  T NAME jump X,Y | run X,Y... | walk X,Y... | turn X,Y|NAME | halt | act N (250 sits, 190 waves, 0 rises)
         look LOOK | fx EFFECT | flies on|off | cast SKILL X,Y [mob [PERCENT]] | swing ACTION X,Y MS | say WORDS | drop ITEM X,Y | gone
  T me shop NAME ITEM:CELL:PRICE... | me shut | me mouse X,Y | T NAME chat CHANNEL WORDS
  T mobs prey NAME|none | T mobs hurt X,Y|NAME CELLS PERCENT | T mobs slash X,Y|NAME CELLS PERCENT | T me life PERCENT | T me drink ITEM | T me place SKILL X,Y
`FILM_BUILT=1` films with the client as last built, `FILM_CELLS=FILE` lists the cells in view that can be stood on.
"""
import os
from pathlib import Path
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parent.parent
WORK = Path(os.environ.get("FILM_WORK", "/tmp/fetih-film"))
CLIENT = WORK / "target/release/client"
SCENES = ROOT / "tools/films"
OUT = ROOT / "build/Reels/Films"
# The game's own sounds beside the music.
GAME = 0.8
# The last scene plays on this long after its length, while the picture goes dark.
TAIL = 1.5

# File, what stands there, what comes there, how often.
PATCHES = [
    ("lib.rs", "mod effect;", "mod effect;\nmod film;", 1),
    ("lib.rs", "    let args = args()?;\n", """    let args = args()?;
    if let Ok(scene) = std::env::var("FILM_SCENE") {
        return film::run(&Args { shot: Some(PathBuf::new()), name: "Hero".into(), server: test_server(Vec::new(), false), ..args }, &scene);
    }
""", 1),
    ("lib.rs", "#[cfg(test)]\nfn test_server", "fn test_server", 1),
    ("lib.rs", "    fn hero_look(&self) -> Look {\n", "    fn hero_look(&self) -> Look {\n        if self.status.ult.is_none() && let Some(worn) = *film::WORN.lock().unwrap() { return worn; }\n", 1),
    # The scene says which map it is on.
    ("lib.rs", "in [welcome, entered].into_iter()", "in [welcome].into_iter()", 1),
    ("lib.rs", "    #[cfg(test)]\n    fn new(args", "    fn new(args", 1),
    ("lib.rs", "vec![(hero_cell, Role::Hero)]", "if film::hides_hero() { Vec::new() } else { vec![(hero_cell, Role::Hero)] }", 1),
    ("lib.rs", "        self.build_ui(gfx, camera, pixels / ui, ui, now);\n",
     "        let ui = film::ui_scale(size, ui);\n        self.build_ui(gfx, camera, pixels / ui, ui, now);\n        if !film::shows_hud() { self.hud_frame.clear(); }\n", 1),
    ("lib.rs", "        look.sand = self.sandstorm(now);\n", """        look.sand = self.sandstorm(now);
        if *film::OLD {
            look = gfx::Graphics { filter: false, smooth_edges: false, sharpen: 0., smoothing: 1, light: 0., rim: 0., water: 0., soft_shadows: 0., clouds: 0., sand: 0., grade: 0., vsync: true };
        }
""", 1),
    ("lib.rs", "let sky = w.id.get().air.as_ref().map", "let sky = w.id.get().air.as_ref().filter(|_| !*film::OLD).map", 1),
    ("lib.rs", "            if hovered_role != Some(Unit::Hero) {\n", "            if !film::hides_hero() {\n", 1),
    ("lib.rs", "let own = (!self.hero.dead()).then(|| {", "let own = (!film::hides_hero()).then(|| {", 1),
    ("lib.rs", "            if let Ok(img) = rx.try_recv() {\n", "            if let Ok(img) = rx.recv() {\n", 1),
    ("lib.rs", "self.hovered = (!far).then(|| self.pointed(camera)).flatten();", "self.hovered = None;", 1),
    ("gfx.rs", "    if copies != Copies::Shrunk\n", """    if *crate::film::OLD
        && let Ok(bytes) = std::fs::read(format!("assets/originals/{path}"))
        && let Ok(img) = tq::tex::decode(&bytes) {
        return Some((Levels::rgba(&img), Vec2::new(img.width as f32, img.height as f32), [0., 0., 1., 1.]));
    }
    if copies != Copies::Shrunk
""", 1),
    ("online.rs", "    fn apply(&mut self, msg: Down", "    pub(crate) fn apply(&mut self, msg: Down", 1),
    ("online.rs", "let silent = o.heard.elapsed() > SILENT;", "let silent = false && o.heard.elapsed() > SILENT;", 1),
    ("online.rs", """            p.hero
                .update(now, &self.world, None, &self.db, &mut p.model);
""", """            if let Some(action) = p.hero.update(now, &self.world, None, &self.db, &mut p.model) {
                self.sound.action(&self.vfs, p.hero.body, p.model.stance(), action);
            }
""", 1),
    # The original counts whole pixels; a film sees each of those as a jolt.
    ("hero.rs", """                }
                .trunc();
                if action""", """                };
                if action""", 1),
    ("sound.rs", """        if self.sink.is_none() {
            return;
        }
        let Some((bytes, (loud, _))) = self.sample(vfs, path) else {
            return;
        };
        let gain = gain.min(gain_of(LOUDEST - loud)) * share;
""", """        let Some((bytes, (loud, _))) = self.sample(vfs, path) else {
            return;
        };
        let gain = gain.min(gain_of(LOUDEST - loud)) * share;
        crate::film::HEARD.lock().unwrap().push((path.to_owned(), gain, speed, delay_ms));
""", 1),
    ("sound.rs", "if path.is_empty() || self.sink.is_none() {", "if path.is_empty() {", 1),
]


def build():
    """Takes in the game as it is now and builds it for films."""
    WORK.mkdir(parents=True, exist_ok=True)
    for name in ("crates", "data"):
        subprocess.run(["rsync", "-a", "--checksum", "--delete", "--exclude", "client/src/film.rs",
                        *sum((["--exclude", f"client/src/{f}"] for f in {p[0] for p in PATCHES}), []),
                        f"{ROOT / name}/", f"{WORK / name}/"], check=True)
    for name in ("Cargo.toml", "Cargo.lock"):
        shutil.copy2(ROOT / name, WORK)
    for name in ("assets", "build", "web"):
        if not (WORK / name).exists():
            (WORK / name).symlink_to(ROOT / name)
    if not (WORK / "target").exists() and (ROOT / "target/release").exists() and os.uname().sysname == "Darwin":
        (WORK / "target").mkdir()
        subprocess.run(["cp", "-cR", ROOT / "target/release", WORK / "target"], check=True)
    texts = {}
    for file, before, after, count in PATCHES:
        text = texts.get(file) or (ROOT / "crates/client/src" / file).read_text()
        if text.count(before) != count:
            raise SystemExit(f"{file} has changed; look again at the patch for: {before}")
        texts[file] = text.replace(before, after) if count else text
    texts["film.rs"] = (ROOT / "tools/film.rs").read_text()
    for file, text in texts.items():
        path = WORK / "crates/client/src" / file
        if not path.exists() or path.read_text() != text:
            path.write_text(text)
    subprocess.run(["cargo", "build", "--release", "-p", "client"], cwd=WORK, check=True,
                   env={**os.environ, "CARGO_INCREMENTAL": "1", "CARGO_PROFILE_RELEASE_LTO": "off", "CARGO_PROFILE_RELEASE_CODEGEN_UNITS": "64"})


def take(name, size, fps, seconds, old=False):
    """The command that plays a scene as raw pictures."""
    env = {**os.environ, "FILM_SCENE": str(SCENES / f"{name}.txt"), "FILM_FPS": str(fps), "FILM_TO": str(seconds),
           "FILM_HEARD": str(WORK / f"{name}.heard"), "FETIH_LANG": "en"}
    if old:
        env |= {"FILM_OLD": "1", "FILM_HEARD": "/dev/null"}
    return subprocess.Popen([CLIENT, "--size", f"{size[0]}x{size[1]}", "--shot", "x"], cwd=WORK, env=env,
                            stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)


def raw(size, fps, source):
    return ["-f", "rawvideo", "-pixel_format", "rgba", "-video_size", f"{size[0]}x{size[1]}", "-framerate", str(fps), "-i", source]


def shoot(name, says, last):
    """One scene without sound."""
    wide, high = size = [int(n) for n in says["size"][0].split("x")]
    out = WORK / f"{name}.mp4"
    length = float(says["length"]) + last * TAIL
    new = take(name, size, 60, length)
    sources, graph, fds = raw(size, 60, f"pipe:{new.stdout.fileno()}"), "[0]format=gbrp", [new.stdout.fileno()]
    if "old" in says:
        # The original draws its pictures one to one.
        line = [tuple(map(float, key.split(":"))) for key in says["old"] if ":" in key]
        b = line[-1][0]
        small = (wide * 3 // 8, high * 3 // 8)
        old = take(name, small, 30, b + 0.1, old=True)
        sources += raw(small, 30, f"pipe:{old.stdout.fileno()}")
        fds.append(old.stdout.fileno())
        w, h = wide // 4, high // 4
        left = str(line[0][1])
        for (t, was), (u, share) in zip(line, line[1:]):
            x = f"clip((T-{t})/{u - t},0,1)"
            left += f"+{share - was}*{x}*{x}*(3-2*{x})"
        across = f"{w}-X" if says["old"][0] == "right" else "X"
        mask = f"255*clip({across}-({left})*{w}+0.5,0,1)"
        graph = (f"[0]format=gbrp[n];[1]scale={wide * 2}:{high * 2}:flags=neighbor,scale={wide}:{high}:flags=area,fps=60,"
                 f"tpad=stop_mode=clone:stop=-1,format=gbrp[o];"
                 f"color=black:s={w}x{h}:r=60,format=gray,geq=lum='{mask}',"
                 f"gblur=0.4,scale={wide}:{high},format=gbrp[m];[o][n][m]maskedmerge")
    subprocess.run(["ffmpeg", "-v", "error", "-y", *sources, "-filter_complex",
                    graph + f",fade=out:st={length - TAIL}:d={TAIL - 0.1}" * last + ",scale=out_color_matrix=bt709:out_range=tv,format=yuv420p", "-t", str(length),
                    "-c:v", "libx264", "-preset", "medium", "-crf", "17", "-maxrate", "40M", "-bufsize", "40M", "-bf", "2", "-colorspace", "bt709", "-color_primaries", "bt709",
                    "-color_trc", "bt709", "-movflags", "+faststart", out], pass_fds=fds, check=True)
    return out


def film(name):
    names, all_says, start, sounds = [name], [], 0.0, []
    for n in names:
        says = {}
        for line in (SCENES / f"{n}.txt").read_text().splitlines():
            words = line.split()
            if words[:1] == ["#!"]:
                if words[1] == "sound":
                    at, path, gain = words[2:]
                    sounds.append((float(at) * 1000, path, float(gain), 1.0))
                says[words[1]] = words[2:]
            elif words[:1] == ["length"]:
                says["length"] = words[1]
        all_says.append(says)
        names += says.get("then", [])
    cuts = [shoot(n, s, n == names[-1]) for n, s in zip(names, all_says)]
    for n, says in zip(names, all_says):
        for line in (WORK / f"{n}.heard").read_text().splitlines():
            ms, path, gain, speed = line.split()
            sounds.append((start * 1000 + float(ms), path, float(gain), float(speed)))
        start += float(says["length"])
    start += TAIL
    track, at = all_says[0]["music"]
    inputs = ["-ss", at, "-i", ROOT / f"assets/game/sound/{track}.mp3"]
    graph = f"[1]aresample=48000,aformat=channel_layouts=stereo,afade=in:d=0.08[m];"
    for i, (ms, path, gain, speed) in enumerate(sounds):
        inputs += ["-i", ROOT / "assets/game" / path]
        graph += (f"[{i + 2}]aresample=48000,asetrate={int(48000 * speed)},aresample=48000,aformat=channel_layouts=stereo,"
                  f"volume={gain * GAME:.3f},adelay={ms:.0f}:all=1[s{i}];")
    graph += "[m]" + "".join(f"[s{i}]" for i in range(len(sounds))) + f"amix={len(sounds) + 1}:normalize=0:duration=first,atrim=0:{start},afade=out:st={start - 2.2}:d=2.2"
    sound = WORK / f"{name}.wav"
    listing = WORK / f"{name}.cuts"
    listing.write_text("".join(f"file '{c}'\n" for c in cuts))
    video = ["-f", "concat", "-safe", "0", "-i", listing]
    subprocess.run(["ffmpeg", "-v", "error", "-y", *video, *inputs, "-filter_complex", graph + "[a]", "-map", "[a]", sound], check=True)
    heard = subprocess.run(["ffmpeg", "-i", sound, "-af", "ebur128", "-f", "null", "-"], capture_output=True, text=True).stderr
    loud = float(heard.rsplit("I:", 1)[1].split()[0])
    OUT.mkdir(parents=True, exist_ok=True)
    subprocess.run(["ffmpeg", "-v", "error", "-y", *video, "-i", sound, "-c:v", "copy", "-af",
                    f"volume={-14 - loud:.2f}dB,alimiter=limit=0.84:level=0,aresample=48000", "-c:a", "aac", "-b:a", "256k",
                    "-movflags", "+faststart", OUT / f"{name}.mp4"], check=True)
    print(OUT / f"{name}.mp4", f"{start:.1f} s, {len(sounds)} sounds")


if __name__ == "__main__":
    if not sys.argv[1:] or not CLIENT.exists() or not os.environ.get("FILM_BUILT"):
        build()
    for name in sys.argv[1:]:
        film(name)
