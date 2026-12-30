"""Local film takes. Run python3 tools/reels.py --help from the repo root."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time
import socket
import secrets
import urllib.request
from contextlib import ExitStack

ROOT = Path.cwd()
OUT = ROOT / "build/Reels"

def run(*cmd, **kw):
    subprocess.run(cmd, check=True, **kw)

def prepare(work):
    for name in ("crates", "data"):
        shutil.copytree(ROOT / name, work / name)
    for name in ("Cargo.toml", "Cargo.lock"):
        shutil.copy(ROOT / name, work)
    for name in ("assets", "build", "web"):
        (work / name).symlink_to(ROOT / name)
    if (ROOT / "target/release").exists() and os.uname().sysname == "Darwin":
        (work / "target").mkdir()
        run("cp", "-cR", ROOT / "target/release", work / "target")
    def patch(file, before, after):
        p = work / "crates/client/src" / file
        source = p.read_text()
        if source.count(before) != 1:
            raise RuntimeError(f"Check capture hook in {file}: {before}")
        p.write_text(source.replace(before, after))
    patch("lib.rs", "let dt = 1000.0 / 144.0;", "let dt = 1000.0 / 30.0;")
    patch("lib.rs", "self.build_ui(gfx, camera, pixels / ui, ui, now);",
          'if std::env::var_os("FILM_UI").is_some() { self.build_ui(gfx, camera, pixels / ui, ui, now); } else { self.minimap = None; }')
    patch("lib.rs", "look.sand = self.sandstorm(now);", """
        look.sand = self.sandstorm(now);
        if std::env::var_os("FILM_OLD").is_some() {
            look.water=0.; look.clouds=0.; look.light=0.; look.rim=0.;
            look.grade=0.; look.sharpen=0.; look.soft_shadows=0.; look.smoothing=1;
        }""")
    patch("lib.rs", "let sky = w.id.get().air.as_ref().map",
          'let sky = w.id.get().air.as_ref().filter(|_|std::env::var_os("FILM_OLD").is_none()).map')
    patch("lib.rs", "index += 1;\n        }\n        now += dt;\n        // The server", """index += 1;
            if index >= if std::env::var_os("FILM_OLD").is_some() {120} else {450} { break; }
        }
        now += dt;
        // The server""")
    patch("gfx.rs", "    if copies != Copies::Shrunk", """
    if std::env::var_os("FILM_OLD").is_some()
        && let Ok(bytes) = std::fs::read(format!("assets/originals/{path}"))
        && let Ok(img) = tq::tex::decode(&bytes) {
        return Some((Levels::rgba(&img),Vec2::new(img.width as f32,img.height as f32),[0.,0.,1.,1.]));
    }
    if copies != Copies::Shrunk""")
    run("cargo", "build", "--release", "-p", "client", "-p", "server", "-p", "web", cwd=work)

def hud(work):
    data = ROOT / "assets/originals/data"
    main = data / "main"
    cmd = ["magick", main / "maindialogbg.dds", "-crop", "1024x114+0+0", "+repage"]
    # gui.ini dialog 130, with a staged hotbar and simulated gauge fills.
    for color, x, w in [("#e21716", 10, 31), ("#165aff", 51, 32)]:
        cmd += ["(", main / "maindialogbg.dds", "-crop", "72x72+10+30", "+repage",
                "-fill", color, "-colorize", "67%", "-alpha", "set", "(",
                "-size", "72x72", "xc:black", "-alpha", "off", "-fill", "white", "-draw", "circle 36,36 36,1", "-alpha", "off",
                ")", "-compose", "CopyOpacity", "-composite", "-crop", f"{w}x72+{x-10}+0",
                "+repage", ")", "-geometry", f"+{x}+30", "-compose", "Over", "-composite"]
    for pos, name in zip([570,618,668,718,768,818,868,919,968],
                         ["querybtn","goodbtn","mission","chatbtn","groupbtn","forge","skill","pkarre","organisebtnnormal"]):
        image = main / (name + ".dds")
        if name == "mission":
            image = data / "interface/style01/action/missionbtnnormal.dds"
        if name in ("forge","skill"):
            image = Path.home() / "Developer/co-clients/win/5939/data/main" / (
                "ForgingBtnNormal.dds" if name == "forge" else "SkillBtn.dds")
        cmd += [image, "-geometry", f"+{pos}+62", "-composite"]
    for slot, icon in enumerate(["1000030","1001040","1002000","410008","skill12","skill18","skill29","act0","act1"]):
        path = data / "itemminicon" if icon.isdigit() else main
        cmd += ["(", path / (icon + ".dds"), "-resize", "33x33", ")", "-geometry",
                f"+{99+42*slot}+70", "-composite"]
    cmd += ["-fill", "#b68834", "-draw", "rectangle 110,109 373,111",
            "-resize", "1080x", work / "hud.png"]
    run(*cmd)

def overlay(work, source, dest):
    hud(work)
    run("ffmpeg", "-loglevel", "error", "-y", "-i", source, "-loop", "1",
        "-framerate", "30", "-i", work / "hud.png", "-filter_complex",
        "[1:v]format=rgba,fade=out:st=3:d=0.76:alpha=1[h];[0:v][h]overlay=0:H-h:shortest=1[v]",
        "-map","[v]","-map","0:a","-c:a","copy","-c:v","libx264","-preset","veryfast",
        "-crf","15","-pix_fmt","yuv420p","-movflags","+faststart",dest)

def encode(work, name, music, start, classic=False, live=False):
    old, new = (work / (name + mode) for mode in ("old","new"))
    if live:
        old = new
    for d, last in [(old,119),(new,449)]:
        if not (d / f"{last:05}.png").exists():
            raise ValueError(f"{d} ended early. Extend the last wait.")
    video = ["ffmpeg","-loglevel","error","-y"]
    for d in ((new,) if live else (new, old)):
        video += ["-framerate","30","-i",d / "%05d.png"]
    video += ["-ss",str(start),"-t","15","-i",ROOT / f"assets/game/sound/{music}.mp3"]
    filters = ("[1:v]trim=start_frame=6,setpts=PTS-STARTPTS,tpad=start=6:start_mode=clone,scale=432:768:flags=area,scale=720:1280:flags=neighbor,"
               "eq=saturation=0.85:contrast=0.96,format=gbrp[o];[0:v]format=gbrp[a];"
               "[a][o]blend=all_expr='if(gt(T,3.76),A,if(lt(T,3),B,lerp(B,A,"
               "clip((T-3)*2.5-0.9*X/W,0,1))))',scale=1080:1920:flags=lanczos:"
               "out_color_matrix=bt709,format=yuv420p")
    if live:
        filters = "[0:v]trim=start_frame=9,setpts=PTS-STARTPTS,tpad=stop=9:stop_mode=clone,scale=1080:1920:flags=lanczos:out_color_matrix=bt709,format=yuv420p"
    if classic:
        hud(work)
        video += ["-loop","1","-framerate","30","-i",work / "hud.png"]
        filters += f"[scene];[{2 if live else 3}:v]format=rgba,fade=out:st=3:d=0.76:alpha=1[h];[scene][h]overlay=0:H-h:shortest=1"
    run(*video,"-filter_complex",filters+"[v]","-map","[v]","-map","1:a" if live else "2:a","-af",
        "loudnorm=I=-16:TP=-1.5:LRA=9,afade=t=in:d=0.45,afade=t=out:st=13.65:d=1.35",
        "-t","15","-c:a","aac","-ar","48000","-b:a","192k","-c:v","libx264",
        "-preset","veryfast","-crf","16","-colorspace","bt709","-color_primaries","bt709",
        "-color_trc","bt709","-movflags","+faststart",OUT / (name + ".mp4"))

# Zoom, music file stem, cue in seconds, style, client script.
SCENES = {
    "Canopy": (.79, "snow", 35, "classic",
        "map phoenix_castle,151,243; preset 0,2; turn 152,245; wait 2800; jump 156,248; "
        "wait 2150; jump 163,252; wait 2200; jump 170,251; wait 2400; turn 168,255; wait 7000"),
    "Crossing": (.84, "snow", 58, "compare",
        "map phoenix_castle,210,195; preset 3,1; wait 650; walk 210,213; wait 4200; "
        "jump 215,226; wait 1800; turn 212,228; wait 2100; jump 220,231; wait 7500"),
    "Hunt": (.87, "shore", 56, "live",
        "map twin_city,361,347; preset 2,2; wait 1800; jump 367,351; wait 1600; fight 8500 q; wait 12000"),
    "Spring": (.73, "desert", 61, "compare",
        "map desert_city,289,467; preset 6,2; wait 1450; jump 288,458; wait 2450; "
        "jump 283,455; wait 1800; turn 279,450; wait 2300; key space; wait 9000"),
    "Armory": (1.05, "bigmap", 88, "ui",
        "map bird_island,717,577; preset 1,2; give 1088000,1; give 1088001,1; give 700073,1; "
        "give 150009,1; give 410301,1; give 1000000,5; wait 900; jump 714,567; wait 2300; "
        "key s; wait 2800; key i; wait 3700; key s; wait 900; key i; wait 400; jump 717,577; wait 5000"),
}

def service(stack, work, program):
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    address = f"127.0.0.1:{port}"
    proc = stack.enter_context(subprocess.Popen(
        [f"target/release/{program}", "--db", work / "local.db", "--bind", address], cwd=work))
    stack.callback(proc.terminate)
    for _ in range(150):
        if proc.poll() is not None:
            break
        try:
            with socket.create_connection(("127.0.0.1", port), timeout=.2):
                return address
        except OSError:
            time.sleep(.1)
    raise RuntimeError(f"{program} did not start")

def capture(work, name, scene):
    zoom, music, cue, style, script = scene
    live = style in ("ui", "live")
    with ExitStack() as services:
        web = "http://" + service(services, work, "web")
        email = "film@example.com"
        password = secrets.token_hex(12)
        body = f"email={email}&password={password}&confirm={password}".encode()
        req = urllib.request.Request(web + "/register", body, {"Origin": web})
        with urllib.request.urlopen(req, timeout=10):
            pass
        run("target/release/server","--db",work / "local.db","--role",email+"=game_master",cwd=work)
        server = service(services, work, "server")
        for mode in (["new"] if live else ["old","new"]):
            env = dict(os.environ, FETIH_EMAIL=email, FETIH_PASSWORD=password)
            if mode == "old":
                env["FILM_OLD"] = "1"
            if style == "ui":
                env["FILM_UI"] = "1"
            run("target/release/client","--server",server,"--web",web,"--name","Arel",
                "--class","trojan","--lang","en","--size","720x1280","--zoom",str(zoom),
                "--script",script,"--frames",work / (name + mode),"--shot",work / "last.png",
                cwd=work,env=env)
    encode(work, name, music, cue, style == "classic", live)

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="""Render a 15s vertical MP4 into build/Reels.
    Edit SCENES to add takes. Requires the local pack, Rust, ffmpeg and, for the classic
    HUD, ImageMagick and the local 5939 client. Use live for unscripted combat,
    ui for real windows, compare for matched passes, classic for comparison with HUD.""")
    parser.add_argument("scene", choices=[*SCENES, "Overlook-HUD"])
    args = parser.parse_args()
    OUT.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="fetih-reel-") as directory:
        work = Path(directory)
        if args.scene == "Overlook-HUD":
            overlay(work, OUT / "01-The-Overlook.mp4", OUT / "Overlook-HUD.mp4")
        else:
            prepare(work)
            capture(work, args.scene, SCENES[args.scene])
