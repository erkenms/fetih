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

if __package__:
    from .film import LOOKS
else:
    from film import LOOKS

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
    patch("lib.rs", "let dt = 1000.0 / 144.0;", """
    let fps = 60;
    let mut held = None;
    let mut original = std::env::var_os("FILM_COMPARE").map(|_| gfx.original(game.vfs.clone()));
    let dt = 1000.0 / fps as f64;
    let guest = std::env::var_os("FILM_GUEST").is_some();
    let duo = std::env::var_os("FILM_DUO").is_some();
    let length = std::env::var("FILM_MS").unwrap_or("15000".into()).parse::<usize>()?;
    let zoom_end = std::env::var("FILM_END").ok().and_then(|v|v.parse::<f32>().ok());
    let mut raw = args.frames.as_ref().map(|p|std::fs::File::create(p.with_extension("rgba"))).transpose()?;
    """)
    patch("lib.rs", "self.build_ui(gfx, camera, pixels / ui, ui, now);",
          'if std::env::var_os("FILM_UI").is_some() { self.build_ui(gfx, camera, pixels / ui, ui, now); } else { self.minimap = None; }')
    for file, before, after, _ in LOOKS:
        patch(file, before, after)
    patch("lib.rs", "if glide.is_some() { at } else { at.round() }", "at")
    patch("lib.rs", """        if let Some(dir) = &args.frames {
            let img = settle(&mut gfx, game, args.size, now, show_cursor)?;
            img.save(dir.join(format!("{index:05}.png")))?;
            index += 1;
        }""", """
        if duo {
            let (mine, other) = if guest {("guest","lead")} else {("lead","guest")};
            std::fs::write(mine, index.to_string())?;
            let start = Instant::now();
            while std::fs::read_to_string(other).ok().and_then(|s|s.parse::<usize>().ok()).is_none_or(|i|i<index) {
                if start.elapsed().as_secs()>20 {bail!("other actor stopped at {index}");}
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
        if let Some(file) = &mut raw {
            if let Some(end) = zoom_end {
                let t = ((now as f32-750.)/6500.).clamp(0.,1.);
                let z = args.zoom.unwrap_or(1.);
                game.zoom = z + (end-z)*t*t*(3.-2.*t);
            }
            // After one second of preroll, dissolve on the same frames as the HUD.
            let x = ((now - 3600.) / 700.).clamp(0., 1.);
            // Sample the original at 30 Hz on the same 60 Hz timeline.
            if let Some(old) = original.as_mut() && x < 1. && index % 2 == 0 {
                held = Some(settle(old, game, args.size, now, false)?);
            }
            let mut img = match held.as_ref() {
                Some(before) if x == 0. => before.clone(),
                _ => settle(&mut gfx, game, args.size, now, false)?,
            };
            if let Some(before) = held.as_ref() && x > 0. && x < 1. {
                let weight = (256. * x * x * (3. - 2. * x)).round() as u16;
                for (pixel, &was) in img.as_mut().iter_mut().zip(before.as_raw()) {
                    *pixel = ((u16::from(*pixel)*weight + u16::from(was)*(256-weight) + 128) >> 8) as u8;
                }
            }
            std::io::Write::write_all(file,img.as_raw())?;
        }
        index += 1;
        if index >= length*fps/1000 {break;}""")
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
    for slot, icon in enumerate(["1000030","1001040","1002000"]):
        path = data / "itemminicon"
        cmd += ["(", path / (icon + ".dds"), "-resize", "37x37", ")", "-geometry",
                f"+{97+42*slot}+68", "-composite"]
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

def encode(work, name):
    _, _, seconds, wide, music, cue, style, _, _ = SCENES[name]
    size = "1280x720" if wide else "720x1280"
    output = "1920:1080" if wide else "1080:1920"
    path = work / (name+".rgba")
    if path.stat().st_size != 3686400 * 60 * (seconds+1):
        raise ValueError(f"Incomplete take {path}")
    cmd = ["ffmpeg","-y","-v","error","-f","rawvideo","-pixel_format","rgba",
           "-video_size",size,"-framerate","60","-ss","1","-i",path,
           "-ss",str(cue),"-t",str(seconds),"-i",ROOT / f"assets/game/sound/{music}.mp3"]
    graph = f"[0:v]scale={output}:flags=lanczos:out_color_matrix=bt709,format=yuv420p"
    if style=="classic":
        hud(work)
        cmd += ["-loop","1","-framerate","60","-i",work / "hud.png"]
        graph += "[scene];[2:v]format=rgba,fade=out:st=2.6:d=0.7:alpha=1[h];[scene][h]overlay=0:H-h:shortest=1"
    dest = OUT / ("Five" if name in ("Letters","Roots","Port","Quiver","Chase") else "V3") / ("Landscape" if wide else "Portrait")
    dest.mkdir(parents=True,exist_ok=True)
    run(*cmd,"-filter_complex",graph+"[v]","-map","[v]","-map","1:a","-af",
        f"loudnorm=I=-16:TP=-1.5:LRA=9,afade=t=in:d=0.2,afade=t=out:st={seconds-.8}:d=0.8",
        "-t",str(seconds),"-ar","48000","-c:a","aac","-b:a","192k","-c:v","libx264",
        "-threads","5","-preset","veryfast","-crf","16","-maxrate","24M","-bufsize","36M","-colorspace","bt709",
        "-color_primaries","bt709","-color_trc","bt709","-movflags","+faststart",dest/(name+".mp4"))

# Start/end zoom, seconds, landscape, track, cue, style, lead script, optional friend.
SCENES = {
    "Letters": (0.83, 0.68, 7, False, "snow", 34, "classic",
        "map phoenix_castle,151,243; preset 6,2; turn 147,246; wait 250; key space",
        "map phoenix_castle,168,251; preset 3,1; wait 1650; jump 159,251; wait 1350; "
        "jump 152,242; wait 950; turn 149,245; wait 650; key space"),
    "Port": (0.74, 0.6, 7, False, "desert", 50, "compare",
        "map desert_city,499,654; preset 4,2; wait 820; jump 493,645; wait 1050; jump 484,636; "
        "wait 2120; jump 474,627; wait 1080; jump 466,618; wait 1240; jump 462,603",
        None),
    "Quiver": (0.84, 0.69, 4, False, "bigmap", 46, "live",
        "map bird_island,847,568; preset 2,2; wait 820; jump 850,574; wait 890; key f; "
        "wait 780; aim; key w",
        None),
    "Chase": (0.69, 0.61, 6, False, "shore", 55, "live",
        "map twin_city,333,305; preset 3,1; wait 850; jump 345,305; wait 980; jump 357,305; "
        "wait 1010; jump 357,295; wait 930; jump 357,283; wait 980; jump 357,271",
        "map twin_city,348,305; preset 5,2; wait 850; run 357,305; jump 357,294; "
        "wait 1100; jump 357,283; wait 1350; jump 357,269; turn 357,280"),
    "Roots": (0.7, 0.86, 7, True, "snow", 55, "live",
        "map phoenix_castle,215,206; preset 3,1; wait 800; jump 217,215; wait 1150; "
        "jump 217,226; run 217,229; turn 217,215; wait 1700; turn 215,232; wait 350; key space",
        "map phoenix_castle,211,197; preset 6,2; wait 900; jump 215,205; wait 1100; "
        "jump 217,212; wait 1350; jump 219,224; run 219,228; turn 216,231; wait 350; key space"),
    "Friends": (0.74, 0.62, 6, False, "snow", 35, "live",
        "map phoenix_castle,169,251; preset 3,1; wait 790; jump 163,252; wait 1010; jump 156,248; "
        "turn 163,252; wait 1250; jump 151,243; turn 148,246",
        "map phoenix_castle,168,253; preset 6,2; wait 1250; jump 162,251; wait 1470; "
        "jump 157,247; wait 1860; jump 152,242; turn 149,245"),
    "Reunion": (0.63, 0.88, 7, True, "snow", 52, "live",
        "map phoenix_castle,169,251; preset 3,1; wait 810; jump 163,252; wait 1050; jump 156,248; "
        "wait 1100; jump 151,243; turn 152,242; wait 1400; turn 148,246; wait 250; key space",
        "map phoenix_castle,152,242; preset 6,2; turn 163,252; wait 3850; turn 151,243; "
        "wait 1750; turn 149,245; wait 350; key space"),
    "OneMoreNight": (0.79, 0.64, 7, False, "snow", 24, "classic",
        "map phoenix_castle,151,243; preset 6,2; turn 148,246; wait 220; key space",
        "map phoenix_castle,153,245; preset 3,1; turn 149,245; wait 200; key space; "
        "wait 2350; key space; wait 1400; jump 156,248; wait 970; jump 163,252; "
        "wait 1100; jump 170,251"),
    "Race": (0.67, 0.58, 6, False, "snow", 12, "live",
        "map phoenix_castle,210,195; preset 0,2; wait 800; jump 215,205; wait 1180; "
        "jump 217,212; wait 1150; jump 215,226; wait 1400; jump 220,231; wait 970; jump 227,233",
        "map phoenix_castle,211,196; preset 3,1; wait 1010; jump 215,207; wait 1170; "
        "jump 217,215; wait 1050; jump 219,224; wait 1100; jump 222,229; wait 1000; jump 227,236"),
    "Oasis": (0.63, 0.74, 6, True, "desert", 21, "live",
        "map desert_city,289,467; preset 7,2; wait 830; jump 288,458; wait 1150; "
        "jump 283,455; turn 279,450; wait 250; key space",
        "map desert_city,290,467; preset 4,1; wait 1240; jump 288,458; wait 1470; "
        "jump 284,455; turn 280,451; wait 430; key space"),
    "Home": (0.7, 0.55, 7, False, "centralplains", 71, "live",
        "map twin_city,334,305; preset 1,2; wait 830; jump 345,305; wait 1220; jump 357,305; "
        "wait 1310; jump 357,294; wait 1190; jump 357,282; wait 1250; jump 357,272; turn 330,250",
        "map twin_city,337,305; preset 3,1; wait 1120; jump 347,305; wait 1450; jump 357,305; "
        "wait 1150; jump 357,294; wait 1270; jump 357,283; wait 1150; jump 357,276; turn 330,250"),
    "Scatter": (0.98, 0.86, 4, True, "bigmap", 70, "live",
        "map bird_island,874,584; preset 2,2; wait 750; jump 868,580; wait 1640; "
        "aim; key w",
        None),
    "Flight": (0.85, 0.64, 5, False, "bigmap", 70, "live",
        "map bird_island,874,584; preset 2,2; wait 750; jump 868,580; wait 960; key f; "
        "wait 1300; aim; key w",
        None),
    "Ramparts": (0.73, 0.51, 7, True, "shore", 56, "compare",
        "map twin_city,332,305; preset 5,2; wait 820; jump 344,305; wait 1180; jump 357,305; "
        "wait 1300; jump 357,294; wait 1250; jump 357,282; wait 1200; jump 357,270; turn 330,250",
        None),
    "Silk": (0.71, 0.57, 7, False, "desert", 48, "classic",
        "map desert_city,502,664; preset 4,2; wait 790; jump 499,654; wait 1250; jump 493,645; "
        "wait 1350; jump 484,636; wait 1450; jump 474,627; wait 1200; jump 466,618",
        None),
    "Canopy": (0.81, 0.63, 7, False, "snow", 35, "classic",
        "map phoenix_castle,151,243; preset 0,2; turn 152,245; wait 1550; jump 156,248; "
        "wait 1650; jump 163,252; wait 1480; jump 170,251; turn 151,243",
        None),
    "Crossing": (0.73, 0.59, 7, True, "snow", 58, "compare",
        "map phoenix_castle,210,195; preset 3,1; wait 520; walk 215,205; wait 2900; "
        "jump 217,215; wait 1140; jump 215,226; turn 217,215",
        None),
    "Spring": (0.78, 0.55, 7, False, "desert", 61, "compare",
        "map desert_city,289,467; preset 6,2; wait 850; jump 288,458; wait 1550; jump 283,455; "
        "turn 279,450; wait 1400; key space",
        None),
    "Armory": (0.85, 0.85, 9, False, "bigmap", 88, "ui",
        "map bird_island,717,577; preset 1,2; give 1088000,1; give 1088001,1; give 700073,1; "
        "give 150009,1; give 410301,1; give 1000000,5; wait 680; jump 714,567; wait 1700; "
        "key s; wait 1450; key i; wait 2450; key s; wait 750; key i; wait 380; jump 717,577",
        None),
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

def film(work, name):
    zoom, end, seconds, wide, _, _, style, script, partner = SCENES[name]
    size = "1280x720" if wide else "720x1280"
    with ExitStack() as services:
        web = "http://" + service(services, work, "web")
        password = secrets.token_hex(12)
        actors = [("Arel", script)]
        if partner:
            actors.append(("Mira",partner))
        for who, _ in actors:
            email = who.lower()+"@example.com"
            body = f"email={email}&password={password}&confirm={password}".encode()
            req = urllib.request.Request(web + "/register", body, {"Origin": web})
            with urllib.request.urlopen(req, timeout=10):
                pass
            run("target/release/server","--db",work / "local.db","--role",email+"=game_master",cwd=work)
        server = service(services, work, "server")
        with ExitStack() as children:
            processes = []
            for who, action in actors:
                env = dict(os.environ,FETIH_EMAIL=who.lower()+"@example.com",FETIH_PASSWORD=password,
                           FILM_MS=str((seconds+1)*1000),FILM_END=str(end))
                if who=="Arel" and style in ("classic","compare"): env["FILM_COMPARE"]="1"
                if style=="ui": env["FILM_UI"]="1"
                if partner: env["FILM_DUO"]="1"
                if who=="Mira": env["FILM_GUEST"]="1"
                cmd = ["target/release/client","--server",server,"--web",web,"--name",who,
                       "--class","trojan","--lang","en","--size",size,"--zoom",str(zoom),
                       "--script",action+"; wait 20000","--shot",work/(who+".png")]
                if who=="Arel": cmd += ["--frames",work/name]
                proc = children.enter_context(subprocess.Popen(cmd,cwd=work,env=env))
                children.callback(proc.terminate)
                processes.append(proc)
            for proc in processes:
                if proc.wait(timeout=360):
                    raise RuntimeError("capture failed")

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="""Render one reel under build/Reels/Five or build/Reels/V3.
    Edit SCENES to direct actors. The first second is preroll. Use live for combat,
    ui for real windows, compare for a 30-to-60 fps dissolve, classic to add the original HUD.
    Requires the local pack, Rust, ffmpeg, and for HUD takes ImageMagick and client 5939.""")
    parser.add_argument("scene", choices=[*SCENES, "Hunt", "Overlook-HUD"])
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="fetih-reel-") as directory:
        work = Path(directory)
        if args.scene == "Overlook-HUD":
            overlay(work, OUT / "01-The-Overlook.mp4", OUT / "Overlook-HUD.mp4")
        else:
            name = "Scatter" if args.scene == "Hunt" else args.scene
            prepare(work)
            film(work, name)
            encode(work, name)
