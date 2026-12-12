// Compiled into the isolated server copy by render.py.
thread_local! { static IMPACTS: std::cell::RefCell<Vec<u32>> = Default::default(); }

pub struct Stage(World, Receiver<Down>);

impl Stage {
    pub fn new() -> Self {
        let mut w = World::new(Vfs::open(&tq::client_dir()).unwrap(),
            Db::open(std::path::Path::new(":memory:")).unwrap()).unwrap();
        w.epoch_ms = 100000.;
        let mut inbox = None;
        for (id, name) in [(1,"Actor"),(2,"Partner")] {
            let name = w.db.login(name, "test", 10).unwrap().unwrap();
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let _peer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
            let (stream, _) = listener.accept().unwrap();
            let (out, rx) = std::sync::mpsc::channel();
            w.joined(id, &name, out, stream);
            if id == 1 { inbox = Some(rx); }
        }
        Self(w, inbox.unwrap())
    }

    pub fn reset(&mut self, key: &str, profession: u8, worn: Vec<Option<net::Stack>>,
        skills: Vec<(u32,usize)>, cells: &[IVec2], partner: bool, shadow: bool, seed: u32, archer: &[Option<net::Stack>]) {
        let w = &mut self.0;
        let map = MapId::by_key("phoenix_castle").unwrap();
        w.epoch_ms = 100000.;
        w.pending.clear();
        w.monsters.clear();
        w.monster_blocks = Blocks::default();
        w.next_monster = 1;
        w.spawns = cells.iter().map(|&at| Spawn { map, at, spread: 0, amount: 1,
            respawn_ms: 60000., kind: "dummy".into() }).collect();
        w.map(map);
        if !partner { w.populate(map); }
        if key=="toxic_fog" {
            for monster in w.monsters.values_mut() { monster.hp=2000; }
        }
        for (id, pos) in [(1,IVec2::splat(64)),(2,if partner { cells[0] } else { IVec2::splat(4) })] {
            let p = w.place_player(id,map,pos.to_array());
            p.team = matches!(key,"roar"|"compassion"|"healing_rain"|"nectar").then_some(1);
            p.heroes.clear();
            p.monsters.clear();
            p.fight = fight::Fighter::new(100000.);
            p.hero.died_at = 0;
            p.hero.shackled_until = 0;
            p.hero.protected_until = 0;
            p.hero.level = 139;
            p.displaced_until = 0.;
            p.moved_at = 100000.;
            p.move_savings = MOVE_SAVINGS_MS;
            p.hero.hp = 10000;
            p.hero.mp = 10000;
            p.hero.skills.clear();
            p.hero.worn.clear();
            p.hero.profession = 10;
            if id == 1 {
                p.hero.worn = worn.clone();
                p.hero.profession = profession;
                if matches!(key,"cure"|"advanced_cure"|"spirit_healing") { p.hero.hp=50; }
                if key=="death" {p.hero.hp=1;}
                if key=="meditation" {p.hero.mp=10;}
                if key=="sit" {p.fight.status.stamina=10;}
                if key=="adrenaline_rush" {p.fight.status.cool(data::get().skills["eagle_eye"].kind,120000.);}
                p.hero.skills = skills.clone();
                p.fight.status.add_xp(100,100000.);
                p.fight.status.shadow = shadow;
                if key == "breath_focus" { p.fight.status.stamina = 60; }
            } else if matches!(key,"magic_defender"|"spell_hit") {
                p.hero.skills=vec![(data::get().skills["fire"].kind,0)];
            } else if matches!(key,"revive"|"pray"|"restore"|"soul_shackle") {
                p.hero.hp = 0;
                p.hero.died_at = 99500;
            } else if matches!(key, "archer_bane" | "archer_bane_miss") {
                if key == "archer_bane" { p.fight.status.fly_until = 110000.; }
                p.hero.profession = 45;
                p.hero.worn = archer.to_vec();
            }
            if matches!(key,"healing_rain"|"nectar") { p.hero.hp=50; }
            if key=="compassion" || key=="serenity" && id==1 || key=="tranquility" && id==2 {
                p.fight.status.poison = Some(rules::status::Poison {share:10,every:3000.,next:103000.,left:10});
            }
            p.look = p.derived_look(100000.);
        }
        self.1.try_iter().for_each(drop);
        if partner {
            w.players.get_mut(&2).unwrap().heroes.insert(1);
            w.players.get_mut(&1).unwrap().heroes.insert(2);
            w.players[&1].tell(w.appearance(2));
        } else {
            for (i,&c) in cells.iter().enumerate() { w.move_monster(i as u32+1,c,false); }
        }
        if w.players[&1].team.is_some() { w.send_team(1); }
        else { w.players[&1].tell(Down::TeamRoster {members:vec![],rules:Default::default()}); }
        w.rng = seed;
    }

    pub fn impacts(&self) -> Vec<u32> {
        IMPACTS.with(|q| std::mem::take(&mut *q.borrow_mut()))
    }

    pub fn tick(&mut self, now:f64, input:Vec<Up>, response:Option<&str>) -> Vec<Down> {
        let w = &mut self.0;
        w.epoch_ms = 100000. + now;
        for cmd in input { w.handle(1,cmd); }
        if let Some(key)=response {
            if matches!(key,"magic_defender"|"spell_hit") {
                w.cast(2,data::get().skills["fire"].kind,net::Aim::Role(net::Target::Hero(1)));
            } else {
                w.swing(2,net::Target::Hero(1),401);
            }
        }
        w.fight_tick(w.epoch_ms);
        self.1.try_iter().collect()
    }
}
