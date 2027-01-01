// Runs the game's own drawing (`crates/sheet`) of a hero's page, or of the guide's figures,
// beside the page.
// What every hero's page reads, asked for at once; the rest is asked for as it's needed.
const always = {
  "copy/data/pic/firelight": "01.dds 02.dds 03.dds 04.dds 05.dds 06.dds 07.dds 08.dds",
  "file/ani": "control.ani control1.ani itemminicon.ani magic.ani minimap.ani chat.ani common.ani effect.ani emotionico.ani",
  "file/art": "blue_window.png character_window.png engraving_garment.png engraving_left.png engraving_leftaccessory.png engraving_rightaccessory.png letters_places.ttf letters_serif.ttf",
  "file/ini": "3deffect.dbc 3deffectobj.dbc 3dflyingobj.ini 3dflyingobjex.ini 3dobj.dbc 3dsimpleobj.dbc 3dsimpleobj.ini 3dtexture.dbc 3dmotion.dbc action3deffect.ini action3deffect1.ini action3deffect2.ini bodymotiontrans.ini chatgui.ini effectpartphy.ini gui.ini magiceffect.ini npcx.ini armet.dbc armor.dbc mount.dbc mountmotion.dbc npc.ini weapon.dbc weaponmotion.dbc",
  // Some of these a pack has not, which is worth knowing at once too.
  "file/ini/tme": "pro_gre_assflo att_fai_ver zf2-e041 thirdcombo_miss ninjapassive poisonmiss hitone nag_bom_ass pro_tir_assflo evendanceburst ia_cir.tme cyclonehandattack.tme dispersionb.tme dispersiong.tme dispersiono.tme dispersionr.tme dispersiony.tme line04.tme longci4_453.tme longci7_453.tme longci8_453.tme poisonblast.tme poisonblast02.tme poisonblast03.tme poisonblast04.tme poisonblast05.tme sector3.tme sector4.tme sector5.tme sector6.tme swordrain4.tme swordrain5.tme swordrain6.tme swordrain7.tme swordrain8.tme windblade4.tme windblade5.tme windblade6.tme windblade7-1.tme windblade8.tme zf2-e068.tme zf2-e070.tme zf2-e072.tme zf2-e337.tme zf2-e338.tme zf2-e339.tme",
  "file/fonts": "arimo.ttf",
};

let files;
const held = new Map();

async function fetchAll(paths) {
  await Promise.all(paths.filter(path => !held.has(path)).map(async path => {
    const answer = await fetch(files + encodeURI(path) + ".bin");
    if (answer.ok) held.set(path, new Uint8Array(await answer.arrayBuffer()));
    else if (answer.status === 404) held.set(path, undefined);
  }));
}

globalThis.ask = path => {
  if (held.has(path)) return held.get(path);
  const request = new XMLHttpRequest();
  request.open("GET", files + encodeURI(path) + ".bin", false);
  request.responseType = "arraybuffer";
  request.send();
  if (request.status === 200) return new Uint8Array(request.response);
  if (request.status === 404) held.set(path, undefined);
};

// What was read is kept inside the program, but not that there is no such file.
function letGo() {
  for (const [path, bytes] of held) if (bytes) held.delete(path);
}

// Draws again as textures come, until none is missing.
async function whole(sheet, draw) {
  for (;;) {
    const picture = draw();
    if (picture) return picture;
    const paths = sheet.asked();
    const names = paths.map(path => path.toLowerCase().replaceAll("\\", "/"));
    await fetchAll(names.map(name => "copy/" + name));
    const plain = names.filter(name => !held.get("copy/" + name));
    await fetchAll(plain.map(name => "file/" + name));
    for (const path of paths) sheet.load(path);
    letGo();
  }
}

async function load(folders) {
  const program = import(files + "sheet.js");
  const paths = Object.entries(folders).flatMap(([folder, names]) =>
    names.split(" ").map(name => `${folder}/${name}`));
  const [made] = await Promise.all([program, fetchAll(paths), program.then(p =>
    p.default({ module_or_path: files + "sheet_bg.wasm.bin" }))]);
  return made;
}

// Draws the figures it is told, each as soon as it can.
async function stage() {
  const { cast } = await load({ "file/ini": always["file/ini"], "file/ini/tme": always["file/ini/tme"] });
  const figures = await cast(new OffscreenCanvas(2, 2));
  onmessage = async ({ data: { names, now } }) => {
    for (const name of names) {
      try {
        const picture = await whole(figures, () => figures.draw(name, now));
        postMessage({ name, picture }, [picture]);
      } catch (error) {
        console.error(name, error);
        postMessage({ name });
      }
    }
    postMessage({ done: true });
  };
  postMessage({ done: true });
}

// Draws the game's window of each item it is told.
async function shop(lang) {
  const { shelf } = await load(always);
  const wares = await shelf(new OffscreenCanvas(2, 2), lang);
  onmessage = async ({ data: id }) => {
    try {
      const picture = await whole(wares, () => wares.draw(id));
      postMessage({ id, picture }, [picture]);
    } catch (error) {
      console.error(id, error);
    }
  };
  postMessage({ ready: true });
}

async function start(hero, lang) {
  const { open } = await load(always);
  const sheet = await open(new OffscreenCanvas(2, 2), hero, lang);
  const picture = await whole(sheet, () => sheet.draw(0));
  postMessage({ picture }, [picture]);
  for (const [i, name] of sheet.names().entries()) {
    const tip = await whole(sheet, () => sheet.tip(i));
    postMessage({ name, rect: [...sheet.rect(i)], tip }, [tip]);
  }
  onmessage = async ({ data }) => {
    const picture = await whole(sheet, () => sheet.draw(data));
    postMessage({ picture }, [picture]);
  };
  postMessage({ ready: true });
}

onmessage = ({ data }) => {
  files = data.files;
  (data.hero ? start(data.hero, data.lang) : data.items ? shop(data.lang) : stage()).catch(error => {
    console.error(error);
    postMessage({ failed: true });
  });
};
