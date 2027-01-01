// Runs the game (`crates/play`) beside its page, or helps the one that does.
import { fetchAll, fetchTextures, filesAt, hold, keepNear, letGo, program } from "./game-files.js";

const WRITTEN = 0, READ = 1, STATE = 2, BELL = 3;
const RING = 1 << 20;
// How long a frame may take up the textures that came, in ms.
const TEXTURES_MS = 6;

// What every hero's entering reads, fetched while the player signs in.
const tables = {
  "ani": `chat.ani common.ani control.ani control1.ani effect.ani emotionico.ani itemminicon.ani
    magic.ani mapitemicon.ani mapscene.ani minimap.ani`,
  "art": `letters_places.ttf orb_frame.png`,
  "data/cursor": `button.cur descyr.cur flower.ani flykiss.ani invite.ani normal.ani pickup.ani pk.ani
    sell.ani trade.ani`,
  "ini": `3deffect.dbc 3deffectobj.dbc 3dflyingobj.ini 3dflyingobjex.ini 3dmotion.dbc 3dobj.dbc
    3dsimpleobj.dbc 3dsimpleobj.ini 3dtexture.dbc action3deffect.ini action3deffect1.ini
    action3deffect2.ini actionsound.ini armet.dbc armor.dbc bodymotiontrans.ini chatgui.ini
    cursor.ini effectpartphy.ini gamemap.dat gui.ini magiceffect.ini mount.dbc mountmotion.dbc
    npc.ini npcx.ini weapon.dbc weaponmotion.dbc`,
  "ini/tme": `att_fai_ver cyclonehandattack.tme dispersionb.tme dispersiong.tme dispersiono.tme
    dispersionr.tme dispersiony.tme evendanceburst hitone ia_cir.tme longci4_453.tme
    longci7_453.tme longci8_453.tme nag_bom_ass ninjapassive poisonblast.tme poisonblast02.tme
    poisonblast03.tme poisonblast04.tme poisonblast05.tme poisonmiss pro_tir_assflo
    swordrain4.tme swordrain5.tme swordrain6.tme swordrain7.tme swordrain8.tme thirdcombo_miss
    windblade4.tme windblade5.tme windblade6.tme windblade7-1.tme windblade8.tme zf2-e041`,
};

let play, game, sockets, helpers;

globalThis.tell = (what, how) => postMessage({ what, how });
globalThis.play = (id, path, looped, skip, delay, speed, gain, volume) =>
  postMessage({ what: "play", id, path, looped, skip, delay, speed, gain, volume });
globalThis.volume = (id, volume) => postMessage({ what: "volume", id, volume });
globalThis.stop = id => postMessage({ what: "stop", id });

globalThis.post = (url, form) => {
  const request = new XMLHttpRequest();
  try {
    request.open("POST", url, false);
    request.timeout = 15000;
    request.setRequestHeader("Content-Type", "application/x-www-form-urlencoded");
    request.send(form);
  } catch {
    return [0];
  }
  return [request.status, request.responseText];
};

// One helper listens to sounds, so that they don't wait for a map's picture.
globalThis.beside = (id, what, how) =>
  helpers[what === "loudness" ? 0 : 1].postMessage({ id, what, how });

class Line {
  constructor(url) {
    const shared = new SharedArrayBuffer(16 + RING);
    const { port1, port2 } = new MessageChannel();
    this.head = new Int32Array(shared, 0, 4);
    this.ring = new Uint8Array(shared, 16);
    this.port = port1;
    sockets.postMessage({ url, shared, port: port2 }, [port2]);
  }

  // Waits until `ready`, for `ms` at most.
  wait(ms, ready) {
    const end = performance.now() + ms;
    for (;;) {
      const bell = Atomics.load(this.head, BELL);
      if (ready()) return;
      const left = end - performance.now();
      if (left <= 0) return;
      Atomics.wait(this.head, BELL, bell, left);
    }
  }

  opened(ms) {
    this.wait(ms, () => Atomics.load(this.head, STATE) !== 0);
    return Atomics.load(this.head, STATE) === 1;
  }

  read(into, ms) {
    const came = () => (Atomics.load(this.head, WRITTEN) - Atomics.load(this.head, READ)) | 0;
    const closed = () => Atomics.load(this.head, STATE) === 2;
    this.wait(ms, () => came() || closed());
    const over = closed();
    const many = came();
    if (!many) return over ? -1 : 0;
    const read = Atomics.load(this.head, READ);
    const at = read & (RING - 1);
    const count = Math.min(many, into.length, RING - at);
    into.set(this.ring.subarray(at, at + count));
    Atomics.store(this.head, READ, (read + count) | 0);
    Atomics.notify(this.head, READ);
    return count;
  }

  write(bytes) {
    if (Atomics.load(this.head, STATE) !== 1) return false;
    this.port.postMessage(bytes.slice());
    return true;
  }

  close() {
    // The other worker may be waiting for room.
    Atomics.store(this.head, STATE, 2);
    Atomics.store(this.head, READ, Atomics.load(this.head, WRITTEN));
    Atomics.notify(this.head, READ);
    this.port.postMessage(null);
  }
}
globalThis.dial = url => new Line(url);

// The textures that came, waiting for their turn.
const ready = [];
let hidden = false, told = 0;

function guard(work) {
  try {
    work();
  } catch (error) {
    fail(error);
  }
}

function fail(error) {
  console.error(error);
  game = undefined;
  postMessage({ what: "failed" });
}

function keep() {
  const changed = play.changed();
  for (let i = 0; i < changed.length; i += 2)
    postMessage({ what: "keep", file: changed[i], text: changed[i + 1] });
}

function frame() {
  if (!game) return;
  let over = false;
  guard(() => {
    const end = performance.now() + TEXTURES_MS;
    while (ready.length && performance.now() < end) game.load(ready.shift());
    if (!ready.length) letGo();
    over = game.frame();
    for (const path of game.asked()) fetchTextures([path]).then(() => ready.push(path));
    const ahead = game.ahead();
    // First come the heroes to choose from, then each place.
    if (ahead.length) keepNear(ahead, told++ > 0);
    keep();
  });
  if (over) postMessage({ what: "leave" });
  else next();
}

// Nobody sees a hidden page, and it gets no frames; the game goes on all the same.
let due, asked;
function next() {
  clearTimeout(due);
  cancelAnimationFrame(asked);
  if (hidden) due = setTimeout(frame, 16);
  else asked = requestAnimationFrame(frame);
}

const events = {
  resize: ([width, height, full]) => game.resize(width, height, full),
  focus: on => game.focus(on),
  move: ([x, y]) => game.mouse_move(x, y),
  leave: () => game.mouse_leave(),
  button: ([button, down]) => game.mouse_button(button, down),
  wheel: ([x, y, lines, pinch]) => game.wheel(x, y, lines, pinch),
  modifiers: held => game.modifiers(held),
  key: ([code, text, down, repeat]) => game.key(code, text, down, repeat),
  ended: id => play.ended(id),
  pad: ([family, buttons, sticks]) => play.pad(family, buttons, new Float32Array(sticks)),
  hide(on) {
    game.hide(on);
    // The frame asked for last comes only once the page is seen again.
    if (hidden !== on && (hidden = on)) next();
  },
};

async function start({ canvas, kept, web, socket, ports }) {
  [sockets, ...helpers] = ports;
  for (const helper of helpers) helper.onmessage = ({ data: { id, numbers, bytes, map } }) =>
    guard(() => {
      for (const [path, file] of map) hold(path, file);
      play.helped(id, numbers ?? new Float32Array(), bytes ?? new Uint8Array());
    });
  play = await program("play", bytes => tell("loaded", bytes));
  for (const [file, text] of kept) play.restore(file, text);
  game = await play.open(canvas, web, socket);
  onmessage = ({ data: [what, how] }) => game && guard(() => events[what](how));
  postMessage({ what: "ready" });
  next();
  keepNear(Object.entries(tables).flatMap(([folder, names]) =>
    names.split(/\s+/).map(name => `${folder}/${name}`)));
}

async function serve(port) {
  // Three workers ask for it together, and one of them may be cut short.
  for (let tries = 1; !play; tries++) {
    try {
      play = await program("play");
    } catch (error) {
      if (tries === 5) throw error;
      await new Promise(done => setTimeout(done, 1000));
    }
  }
  // What it reads of a map goes with the answer: the hero is often on the way there.
  const read = globalThis.ask, map = new Map();
  globalThis.ask = path => {
    const bytes = map.get(path) ?? read(path);
    if (bytes && /^file\/(map|ani|ini)\//.test(path)) map.set(path, bytes);
    return bytes;
  };
  const answer = async ({ id, what, how }) => {
    let help;
    try {
      // A map's picture is of a thousand, and the game waits for none of them.
      await fetchAll(play.before_help(what, how), "low");
      help = play.help(what, how);
    } catch (error) {
      console.error(what, how, error);
    }
    const [numbers, bytes] = [help?.numbers(), help?.bytes()];
    help?.free();
    letGo();
    port.postMessage({ id, numbers, bytes, map }, bytes ? [bytes.buffer] : []);
    map.clear();
  };
  // One at a time, as they share what was fetched; the newest first, as the hero is there now.
  const jobs = [];
  let busy = false;
  port.onmessage = async ({ data }) => {
    jobs.push(data);
    if (busy) return;
    busy = true;
    while (jobs.length) await answer(jobs.pop());
    busy = false;
  };
}

onmessage = ({ data }) => {
  filesAt(data.files);
  (data.help ? serve(data.help) : start(data)).catch(fail);
};
