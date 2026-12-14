
thread_local! {
    static INPUT: std::cell::RefCell<Vec<net::Up>> = Default::default();
    /// The sounds the client asked for since the last frame.
    static SOUNDS: std::cell::RefCell<Vec<String>> = Default::default();
}

/// Lays each sound heard over the clip at the frame it was asked for.
fn add_sounds(g: &Game, out: &std::path::Path, key: &str, heard: &[(usize, String)]) -> Result<()> {
    if heard.is_empty() { return Ok(()); }
    let dir = out.join("sounds");
    std::fs::create_dir_all(&dir)?;
    let mut cmd = std::process::Command::new("ffmpeg");
    cmd.args(["-loglevel","error","-y","-i"]).arg(out.join(format!("{key}.mp4")));
    let mut mix = String::new();
    let mut n = 0;
    for (frame, path) in heard {
        let Some(bytes) = g.vfs.read(path) else { continue };
        let file = dir.join(path.replace(['/','\\'], "_"));
        std::fs::write(&file, bytes)?;
        n += 1;
        cmd.arg("-i").arg(&file);
        let ms = frame * 1000 / 30;
        mix += &format!("[{n}:a]aresample=44100,aformat=channel_layouts=stereo,adelay={ms}|{ms}[s{n}];");
    }
    if n == 0 { return Ok(()); }
    mix += &(1..=n).map(|i| format!("[s{i}]")).collect::<String>();
    mix += &format!("amix=inputs={n}:normalize=0:duration=longest[a]");
    let mixed = out.join(format!("{key}.sound.mp4"));
    cmd.args(["-filter_complex",&mix,"-map","0:v","-map","[a]","-c:v","copy","-c:a","aac","-b:a","160k","-shortest","-movflags","+faststart"]).arg(&mixed);
    anyhow::ensure!(cmd.status()?.success(),"sound mix failed for {key}");
    std::fs::rename(mixed, out.join(format!("{key}.mp4")))?;
    Ok(())
}

#[test]
fn record_previews() -> Result<()> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let out = PathBuf::from(std::env::var("PREVIEW_DIR")?);
    let mut g = test_game_on(test_server(vec![],false)).context("missing client")?;
    let mut stage = server::Stage::new();
    let adapter = pollster::block_on(wgpu::Instance::default().request_adapter(&Default::default())).context("no GPU")?;
    let (device, queue) = gfx::device(&adapter)?;
    let mut gfx = Gfx::new(device,queue,g.vfs.clone());
    let size = (768,576);
    let start = IVec2::splat(64);
    let mut keys: Vec<_> = data::get().skills.keys().map(String::as_str).collect();
    keys.sort();
    keys.extend(["melee","archery","throwing_knife","jump","run","duel","sit","receive_hit","spell_hit","dodge","death","miss","archer_bane_miss","jump_attack"]);
    let requested = std::env::var("PREVIEW_KEYS")?;
    for key in requested.split(',').filter(|s|!s.is_empty()) {
        anyhow::ensure!(keys.contains(&key),"unknown scene {key}");
    }
    g.become_class(2,debug::Preset::Maxed);
    let archer = g.ui.inv.stacks().1;
    for key in keys {
        if !requested.is_empty() && !requested.split(',').any(|s| s==key) { continue; }
        let skill_key = if key == "archer_bane_miss" { "archer_bane" } else { key };
        let id = data::get().skills.get(skill_key).map_or(0,|s|s.kind);
        if id != 0 {
            let mut levels = std::fs::File::create(out.join(format!("{key}.levels")))?;
            for (level, rank) in g.ui.magics[&id].ranks.iter().enumerate() {
                writeln!(levels, "{level}\t{}\t{}\t{}", rank.need_level, rank.need_exp, rank.desc_ex.replace(['\r','\n','\t'], " "))?;
            }
        }
        let class = match key {
            "archery"|"throwing_knife" => 2,
            "miss"|"jump_attack"|"scent_sword"|"melee"|"duel"|"jump"|"run" => 0,
            _ => [15,25,45,55,65,75,145].iter().position(|&p|skill::class_skills(p).contains(&id)).unwrap_or(6)
        };
        g.apply(net::Down::Entered(g.world.id),0.);
        g.hero = Hero::new(&g.world,start,hero::Profession(10),139);
        g.hero_numbers.clear();
        g.rng = Rng(1);
        g.become_class(class,debug::Preset::Maxed);
        let weapon = g.ui.magics.get(&id).map_or(0,|m|m.weapon);
        let blade = match key {
            "bloody_scythe"|"mortal_drag" => 511,
            "scent_sword" => 420,
            "throwing_knife" => 613,
            "fatal_cross"|"mortal_strike"|"twilight_dance" => 614,
            "fatal_spin" => 616,
            _ if weapon==613 => 613,
            _ => 0
        };
        if blade!=0 {
            let item = g.ui.items.values().filter(|i|i.id/1000==blade).max_by_key(|i|(i.level,i.id)).map(|i|Stack{id:i.id,amount:1});
            g.ui.inv.worn[Gear::Right as usize]=item;
            g.ui.inv.worn[Gear::Left as usize]=if blade==511 {None} else {item};
            g.refresh_model();
        }
        let passive = matches!(key,"mortal_strike"|"fatal_spin"|"triple_attack"|"windstorm"|"gaping_wounds"|"black_spot"|"adrenaline_rush");
        let dead = matches!(key,"revive"|"pray"|"restore"|"soul_shackle");
        let incoming = matches!(key,"death"|"dodge"|"counter_kill"|"shield_block"|"adrenaline_rush"|"defensive_stance"|"magic_defender"|"receive_hit"|"spell_hit"|"iron_shirt"|"shield");
        let team = matches!(key,"roar"|"compassion"|"healing_rain"|"nectar");
        let partner = incoming || dead || team || matches!(key,"tranquility"|"magic_shield"|"stigma"|"star_of_accuracy"|"archer_bane"|"archer_bane_miss"|"poison_star"|"duel"|"adrenaline_rush");
        let shadow = key=="throwing_knife" || g.ui.magics.get(&id).is_some_and(|m|m.needs_status==skill::SHADOW);
        g.status.shadow=shadow;
        let follow = matches!(key,"cyclone"|"super_cyclone"|"shadow_clone"|"superman"|"fatal_strike"|"oblivion"|"intensify"|"kinetic_spark"|"blade_flurry"|"spirit_focus"|"accuracy");
        let action = if key=="adrenaline_rush" {data::get().skills["eagle_eye"].kind} else if key == "miss" { data::get().skills["fast_blade"].kind } else {id};
        let mut known = vec![];
        for kind in [id,action] {
            if kind!=0 && !known.iter().any(|&(k,_)|k==kind) { known.push((kind,g.ui.magics[&kind].ranks.len()-1)); }
        }
        g.hero.skills=known.iter().map(|&(id,level)|skill::Skill{id,level}).collect();
        let distance = match key {
            "archery"|"throwing_knife"|"jump"|"run"|"jump_attack"|"miss"|"fatal_cross"|"fast_blade"|"scent_sword" => 5,
            "gale_bomb" => 1,
            "radiant_palm"|"bloody_scythe"|"archer_bane_miss" => 2,
            "mortal_drag"|"blade_tempest" => 4,
            _ if incoming || passive || follow || id==0 => 1,
            _ if dead => 2,
            _ if team || matches!(key,"magic_shield"|"stigma"|"star_of_accuracy"|"tranquility"|"krakens_revenge"|"blackbeards_rage") => 2,
            _ => g.ui.magics[&action].ranks.last().unwrap().distance.clamp(1,4)
        };
        let dest = start + IVec2::new(distance,-distance);
        let mut cells=vec![dest];
        let haste = matches!(key,"cyclone"|"super_cyclone"|"oblivion"|"blade_flurry");
        let blink = key=="fatal_strike";
        let vortex = key=="shuriken_vortex";
        if haste { cells[0]=start+IVec2::new(4,-3); }
        if blink {
            cells = [(4,-3),(-1,5),(-5,1),(2,4),(1,-5)].map(|(x,y)| start+IVec2::new(x,y)).to_vec();
        }
        if matches!(key,"scatter"|"arrow_rain"|"hercules"|"twilight_dance"|"shuriken_vortex"|"kinetic_spark"|"fire_circle"|"whirlwind_kick"|"dagger_storm"|"cannon_barrage"|"fatal_spin"|"mortal_strike"|"scurvy_bomb"|"blistering_wave"|"lightning"|"speed_lightning"|"volcano"|"fire_of_hell") {
            cells.extend([dest+IVec2::splat(2),dest-IVec2::splat(2)]);
        }
        if matches!(key,"fast_blade"|"scent_sword"|"fatal_cross"|"blade_tempest"|"radiant_palm") {
            cells = [(1,-1),(2,-3),(4,-4)].map(|(x,y)| start+IVec2::new(x,y)).to_vec();
        }
        if key=="toxic_fog" {
            cells = [dest, dest+IVec2::new(-3,1), dest+IVec2::new(-1,3)].to_vec();
        }
        if key=="bloody_scythe" {
            cells = [(2,-2),(-2,2),(2,2)].map(|(x,y)| start+IVec2::new(x,y)).to_vec();
        }
        if key=="gale_bomb" {
            cells = [(2,0),(0,-2),(-1,0)].map(|(x,y)| start+IVec2::new(x,y)).to_vec();
        }
        if matches!(key,"blackbeards_rage"|"krakens_revenge") {
            cells = [(2,-2),(-1,-3),(3,1),(-3,-1),(1,3)].map(|(x,y)| start+IVec2::new(x,y)).to_vec();
        }
        if vortex {
            cells = [(3,-2),(-2,3),(0,-1)].map(|(x,y)| start+IVec2::new(x,y)).to_vec();
        }
        if !partner && !follow && g.ui.magics.get(&id).is_some_and(|m|matches!(m.sort,skill::AURA|skill::HEAL|skill::MEDITATE|skill::TRANSFORM|skill::STATUS|skill::SERENITY)) || matches!(key,"jump"|"run"|"sit"|"miss") {cells.clear();}
        let seed = (1..1000000u32).find(|&s| {let mut r=Rng(s); if key=="dodge" {r.below(100)==0} else if incoming { r.below(100)==99 && r.below(100)<6 && r.below(100)<10 }
            else { r.below(100)<5 && r.below(100)<10 }}).unwrap();
        stage.reset(key,g.hero.profession.0,g.ui.inv.stacks().1,known,&cells,partner,shadow,seed,&archer);
        INPUT.with(|q|q.borrow_mut().clear());
        let to=g.world.cell_to_world(dest);
        g.hero.turn_to(to);
        let mid=g.hero.pos-Vec2::Y*if key=="counter_kill" {150.} else {78.};
        let scale=1.08;
        let mut camera=Camera{origin:mid-Vec2::new(384.,288.)/scale,scale};
        let mut log=std::fs::File::create(out.join(format!("{key}.txt")))?;
        let mut encoder=Command::new("ffmpeg").args(["-loglevel","error","-y","-f","rawvideo","-pix_fmt","rgba","-s","768x576","-r","30","-i","-","-an","-c:v","libx264","-threads","3","-preset","veryfast","-crf","16","-pix_fmt","yuv420p","-movflags","+faststart"])
            .arg(out.join(format!("{key}.mp4"))).stdin(Stdio::piped()).spawn()?;
        let focus=matches!(key,"intensify"|"spirit_focus");
        SOUNDS.with(|q|q.borrow_mut().clear());
        let mut heard=vec![];
        for frame in 0..if key=="toxic_fog" {285} else if vortex {225} else if haste || blink {180} else if focus {240} else if matches!(key,"death"|"counter_kill") {180} else if follow || matches!(key,"twilight_dance"|"shuriken_vortex"|"dagger_storm") {150} else {105} {
            let now=frame as f64*1000./30.;
            if frame==12 {
                if key=="sit" {g.hero.gesture(hero::SIT,now,&g.vfs,&g.db,&mut g.model);}
                else if incoming && (id==0 || passive) {}
                else if dead { g.on_the_dead(action,0,now); }
                else if key=="jump" {g.hero.jump_to(dest);}
                else if key=="jump_attack" {g.hero.jump_to(dest-IVec2::new(1,-1));}
                else if key=="run" {g.hero.walk_to_point(to);}
                else if passive || action==0 {
                    if partner {g.foe=Some(2);} else {g.target=Some(0);}
                } else {
                    let m=&g.ui.magics[&action];
                    let aim=match m.sort {
                        _ if partner && !incoming && !team=>Aim::Role(Target::Peer(2)),
                        skill::AREA if m.target & skill::AT_CELL!=0=>Aim::Cell(dest),
                        skill::FAN|skill::FOG|skill::STORM|skill::SCURVY_BOMB|skill::GALE_BOMB|skill::CANNON_BARRAGE|skill::LINE|skill::WAVE|skill::RADIANT_PALM|skill::BLADE_TEMPEST|skill::KRAKENS_REVENGE|64|71|76=>Aim::Cell(dest),
                        skill::ATTACK|skill::DASH_HIT|skill::MORTAL_DRAG|skill::BLACKBEARDS_RAGE|74=>Aim::Role(Target::Monster(0)),
                        _=>Aim::Hero,
                    };
                    g.spell=Some((action,aim));
                }
            }
            if blink && (54..=102).contains(&frame) && (frame-54)%12==0 {
                g.target=Some((frame-54)/12);
            }
            if matches!(key,"fly"|"elementary_fly"|"invisibility"|"water_elf"|"night_devil"|"divine_hare"|"golem"|"path_of_shadow") && matches!(frame,45|78) {
                let offset = if frame==45 {(-3,2)} else {(3,-2)};
                g.hero.walk_to_point(g.world.cell_to_world(start+IVec2::from(offset)));
            }
            if haste || vortex {
                let waypoint = match frame {
                    42 => Some((-4,3)),
                    56 if haste => Some((3,4)),
                    78 if vortex => Some((3,4)),
                    72 if haste => Some((3,-2)),
                    108 if vortex => Some((4,-3)),
                    149 if vortex => Some((-3,-3)),
                    _ => None,
                };
                if let Some((x,y))=waypoint {
                    g.hero.walk_to_point(g.world.cell_to_world(start+IVec2::new(x,y)));
                }
                if haste && frame==95 { g.target=Some(0); }
            }
            if (follow && !blink && !haste && frame==if focus {171} else {54}) || (key=="jump_attack" && frame==40) {g.target=Some(0);}
            if key=="adrenaline_rush" && frame==72 { g.spell=Some((action,Aim::Role(Target::Peer(2)))); }
            g.update(now);
            let input=INPUT.with(|q|std::mem::take(&mut *q.borrow_mut()));
            for msg in &input {writeln!(log,"{frame} > {msg:?}")?;}
            for path in SOUNDS.with(|q|std::mem::take(&mut *q.borrow_mut())) {
                writeln!(log,"{frame} sound {path}")?;
                heard.push((frame,path));
            }
            let response = (incoming && (frame==42 || (key=="adrenaline_rush" && frame==12))).then_some(key);
            for msg in stage.tick(now,input,response) {
                writeln!(log,"{frame} < {msg:?}")?;
                g.apply(msg,now);
            }
            for kind in stage.impacts() { writeln!(log,"{frame} impact {kind}")?; }
            if matches!(key,"triple_attack"|"windstorm"|"fatal_strike"|"counter_kill"|"shield_block"|"dodge") {
                let pose=g.hero.pose(now,&mut g.model,&g.vfs,&g.db);
                writeln!(log,"{frame} pose {} {:.2}",pose.action,pose.frame)?;
            }
            /*SHAKE*/
            loop {
                gfx.receive();
                g.build(&mut gfx,&camera,size,now);
                if gfx.loading()==0 {break;}
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            let image=gfx.screenshot(size,&[(&camera,&g.frame),(&camera,&g.ui_frame)],0)?;
            encoder.stdin.as_mut().unwrap().write_all(image.as_raw())?;
        }
        drop(encoder.stdin.take());
        anyhow::ensure!(encoder.wait()?.success(),"encoder failed for {key}");
        add_sounds(&g,&out,key,&heard)?;
        println!("Rendered {key}");
    }
    Ok(())
}
