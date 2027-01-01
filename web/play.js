// The game's page: it lends the game a canvas, tells it what the player does, and has the
// speakers, the pointer's pictures and the files the game keeps. The game runs in a worker.
const { version, socket, email, session } = document.body.dataset;
const canvas = document.querySelector("canvas");
const files = `${location.origin}/game/${version}/`;
const KEPT = "fetih/";

const script = name => new Worker(`/${name}.js?${version}`, { type: "module" });

const screen = document.querySelector("main");
const bar = screen.querySelector("progress");
const percent = new Intl.NumberFormat(document.documentElement.lang, { style: "percent" });
function loaded(bytes) {
  bar.value = bytes;
  screen.querySelector("output").value = percent.format(Math.floor(bar.position * 100) / 100);
}
loaded(0);

let playing = false;

const workers = [];
const run = name => {
  workers.push(script(name));
  return workers.at(-1);
};

// Tells the website what went wrong, for its log: each thing once.
const faults = new Set();
let gpu = "";
function tellFault(what, why) {
  why = String(why ?? "");
  if (leaving()) return setTimeout(tellFault, LEAVING_MS, what, why);
  console.warn(what, why);
  if (faults.size >= 15 || faults.has(what + why)) return;
  faults.add(what + why);
  const system = `${navigator.userAgent} ${gpu}`.trim();
  const body = new URLSearchParams({ from: "browser", what, why: why.slice(0, 4000), build: version, system });
  fetch("/fault", { method: "POST", keepalive: true, body }).catch(() => {});
}

// As the player leaves, the browser cuts off what is still on its way: that is no fault.
const LEAVING_MS = 3000;
let left = -Infinity;
const leaving = () => performance.now() - left < LEAVING_MS;
for (const name of ["beforeunload", "pagehide"])
  addEventListener(name, () => left = performance.now());
// Back again, what was cut off stays so.
addEventListener("pageshow", event => event.persisted && location.reload());

// The game can't go on, and the page says why: `line` is one of its `data-`. Its connection goes
// with it, so that the hero doesn't stand there alone.
let over = false;
function end(line, what, why) {
  if (over) return;
  if (leaving()) return setTimeout(end, LEAVING_MS, line, what, why);
  over = true;
  tellFault(what, why);
  for (const one of workers) one.terminate();
  clearTimeout(waiting);
  const told = document.body.dataset;
  const alert = screen.querySelector("[role=alert]");
  const br = () => document.createElement("br");
  const again = Object.assign(document.createElement("a"), { href: "/play", textContent: told.again });
  alert.prepend(told[line], br(), ...line === "failed" ? [] : [again, br()]);
  alert.hidden = false;
  screen.classList.remove("waits");
  screen.hidden = false;
  screen.querySelector(".loading").hidden = true;
  canvas.hidden = true;
  playing = false;
  for (const sound of sounds.values()) sound.stop();
  sounds.clear();
}

addEventListener("error", ({ message, filename, lineno }) =>
  tellFault("page_failed", `${message} ${filename}:${lineno}`));
addEventListener("unhandledrejection", ({ reason }) => tellFault("page_failed", reason?.stack ?? reason));

// What is heard.

const speakers = new AudioContext();
const sounds = new Map();
const heard = new Map();
const isMusic = path => path.endsWith(".mp3");

async function bytesOf(path) {
  for (let tries = 0; ; tries++) {
    const answer = await fetch(`${files}file/${encodeURI(path)}.bin`).catch(() => undefined);
    if (answer?.ok) return answer.arrayBuffer();
    // The website sends only so many big files at once, and is away while it is published.
    const busy = !answer || answer.status === 429 || answer.status >= 502;
    if (!busy || tries === 20) throw new Error(`no ${path}`);
    await new Promise(done => setTimeout(done, 500));
  }
}

function samples(path) {
  const sound = heard.get(path) ?? bytesOf(path).then(bytes => speakers.decodeAudioData(bytes));
  sound.catch(() => heard.delete(path));
  // The last heard stays longest: unpacked, all the game's sounds are too many to keep.
  heard.delete(path);
  heard.set(path, sound);
  if (heard.size > 200) heard.delete(heard.keys().next().value);
  return sound;
}

function play({ id, path, looped, skip, delay, speed, gain, volume }) {
  const loud = new GainNode(speakers, { gain: gain * volume });
  loud.connect(speakers.destination);
  const due = speakers.currentTime + delay / 1000;
  const sound = { gain, loud, stopped: false, stop() { this.stopped = true; loud.disconnect(); } };
  sounds.set(id, sound);
  const ended = () => {
    if (!sounds.delete(id)) return;
    sound.stop();
    say("ended", id);
  };
  const begin = isMusic(path) ? async () => {
    // Unpacked whole, a song would take a hundred megabytes.
    const song = new Audio(URL.createObjectURL(new Blob([await bytesOf(path)], { type: "audio/mpeg" })));
    if (sound.stopped) return URL.revokeObjectURL(song.src);
    song.loop = looped;
    song.onended = ended;
    speakers.createMediaElementSource(song).connect(loud);
    sound.stop = () => {
      sound.stopped = true;
      song.pause();
      loud.disconnect();
      URL.revokeObjectURL(song.src);
    };
    sound.start = () => song.paused && song.play().catch(() => {});
    sound.start();
  } : async () => {
    const buffer = await samples(path);
    if (sound.stopped) return;
    // Else all of them would be heard at once with the first touch.
    if (!looped && speakers.state !== "running") return ended();
    const source = new AudioBufferSourceNode(speakers, { buffer, loop: looped, playbackRate: speed });
    source.connect(loud);
    source.onended = ended;
    source.start(Math.max(due, speakers.currentTime), skip / 1000);
    sound.stop = () => {
      sound.stopped = true;
      source.onended = null;
      source.stop();
      loud.disconnect();
    };
  };
  begin().catch(error => {
    tellFault("sound_failed", `${path}: ${error}`);
    ended();
  });
}

// A browser lets a page be heard once the player has touched it.
function wake() {
  if (speakers.state !== "running") speakers.resume();
  // At once: Safari lets each song begin only while a touch is being handled.
  for (const sound of sounds.values()) sound.start?.();
}

// What the game asks for.

const pointers = new Map();
let pointed = "", shown = true;
function point() {
  canvas.style.cursor = shown ? pointers.get(pointed) ?? "default" : "none";
}

let waiting, panic;
const asked = {
  loaded: ({ how }) => loaded(how),
  // The game can show nothing meanwhile.
  waits({ how }) {
    clearTimeout(waiting);
    if (!playing) return;
    screen.classList.toggle("waits", how);
    if (how) waiting = setTimeout(() => screen.hidden = false, 1000);
    else screen.hidden = true;
  },
  ready() {
    screen.hidden = true;
    begin();
  },
  failed({ how, offline }) {
    if (offline) end("offline", "offline", how);
    else if (how.includes("no GPU")) end("gpu", "no_gpu", how);
    else end("stopped", "crashed", panic ? `${panic}\n${how}` : how);
  },
  // Comes before `failed`, which has only where.
  panicked: ({ how }) => panic = how,
  fault({ how }) {
    const [what, ...why] = how.split("\n");
    tellFault(what, why.join("\n"));
  },
  gpu: ({ how }) => gpu = how,
  play,
  volume({ id, volume }) {
    const sound = sounds.get(id);
    sound?.loud.gain.setTargetAtTime(sound.gain * volume, speakers.currentTime, 0.01);
  },
  stop({ id }) {
    sounds.get(id)?.stop();
    sounds.delete(id);
  },
  keep({ file, text }) {
    // The login is the website's own cookie.
    if (file === "account") text = text?.split("\n")[0];
    try {
      if (text === undefined) localStorage.removeItem(KEPT + file);
      else localStorage.setItem(KEPT + file, text);
    } catch (error) {
      console.warn(file, error);
    }
  },
  pointer({ how }) {
    const [kind, frame, x, y, hex] = how.split(" ");
    const png = String.fromCharCode(...hex.match(/../g).map(b => parseInt(b, 16)));
    pointers.set(`${kind} ${frame}`, `url(data:image/png;base64,${btoa(png)}) ${x} ${y}, default`);
    point();
  },
  point({ how }) {
    pointed = how;
    point();
  },
  cursor({ how }) {
    shown = !!how;
    point();
  },
  full({ how }) {
    if (!how) return document.exitFullscreen().catch(() => {});
    // In full screen some browsers give the game even the keys that close a tab.
    document.documentElement.requestFullscreen()
      .then(() => navigator.keyboard?.lock?.().catch(() => {}), () => say("resize", size()));
  },
  open({ how }) {
    open(how, "_blank", "noopener");
  },
  leave() {
    playing = false;
    location.assign("/");
  },
  call() {
    document.title = "(!) Fetih Online";
  },
  rumble({ how }) {
    const [strongMagnitude, weakMagnitude] = [0.9 * how, 0.6 * how];
    touched()?.vibrationActuator
      ?.playEffect("dual-rumble", { duration: 180, strongMagnitude, weakMagnitude })
      .catch(() => {});
  },
};

// What the player does.

const say = (what, how) => worker.postMessage([what, how]);
const scale = () => devicePixelRatio;
const size = () => [
  Math.round(innerWidth * scale()),
  Math.round(innerHeight * scale()),
  !!document.fullscreenElement,
];

const mac = navigator.platform.startsWith("Mac");
let held = 0;
const down = new Set();
// AltGr, which types, says that it is Ctrl and Alt. Firefox calls a Mac's Option so too.
const typingKey = event => !mac && event.getModifierState("AltGraph");
function modifiers(event) {
  const typing = typingKey(event);
  const now = event.shiftKey | (event.ctrlKey && !typing) << 1 | (event.altKey && !typing) << 2
    | event.metaKey << 3;
  if (now !== held) say("modifiers", held = now);
}

function text(event) {
  if (event.key === "Dead" || [...event.key].length !== 1) return;
  // On a Mac, Option writes the letters' other signs.
  const held = event.ctrlKey || event.metaKey || event.altKey && !mac;
  return held && !typingKey(event) ? undefined : event.key;
}

function begin() {
  const resize = () => say("resize", size());
  addEventListener("resize", resize);
  // On to a screen of other pixels, the page may keep its size.
  const denser = () => {
    matchMedia(`(resolution: ${scale()}dppx)`).addEventListener("change", () => {
      resize();
      denser();
    }, { once: true });
  };
  denser();
  document.addEventListener("fullscreenchange", resize);
  const focus = () => {
    document.title = "Fetih Online";
    say("focus", true);
  };
  addEventListener("focus", focus);
  addEventListener("blur", () => {
    down.clear();
    say("modifiers", held = 0);
    say("focus", false);
  });
  document.addEventListener("visibilitychange", () => say("hide", document.hidden));

  const at = event => say("move", [event.clientX * scale(), event.clientY * scale()]);
  addEventListener("mousemove", at);
  document.addEventListener("mouseleave", event => event.buttons || say("leave"));
  addEventListener("mousedown", event => {
    event.preventDefault();
    wake();
    window.focus();
    modifiers(event);
    at(event);
    say("button", [event.button, true]);
  });
  addEventListener("mouseup", event => {
    event.preventDefault();
    say("button", [event.button, false]);
  });
  addEventListener("contextmenu", event => event.preventDefault());
  addEventListener("wheel", event => {
    event.preventDefault();
    const [x, y] = [-event.deltaX, -event.deltaY];
    // Two fingers on a trackpad come as a wheel with a Ctrl that no one holds.
    const pinch = event.ctrlKey && !down.has("ControlLeft") && !down.has("ControlRight");
    if (!pinch) modifiers(event);
    const notches = event.wheelDeltaY / 120;
    if (pinch) say("wheel", [0, y, false, true]);
    else if (event.deltaMode) say("wheel", [x / 3, y / 3, true, false]);
    else if (notches && Number.isInteger(notches) && Math.abs(y) >= 50) say("wheel", [0, notches, true, false]);
    else say("wheel", [x * scale(), y * scale(), false, false]);
  }, { passive: false });

  addEventListener("keydown", event => {
    if (!playing) return;
    wake();
    modifiers(event);
    // One let go with Cmd, and still held, is pressed anew.
    const repeat = event.repeat && down.has(event.code);
    down.add(event.code);
    // The browser's own full screen, and its tools; and pasting comes as an event of its own.
    if (event.code === "F11" || event.metaKey && event.altKey) return;
    if (event.key.toLowerCase() === "v" && (event.ctrlKey || event.metaKey)) return;
    event.preventDefault();
    say("key", [event.code, text(event), true, repeat]);
  });
  addEventListener("keyup", event => {
    modifiers(event);
    // A Mac doesn't say that a key is let go while Cmd is held.
    const gone = mac && event.key === "Meta" ? [...down] : [event.code];
    for (const code of gone) {
      down.delete(code);
      say("key", [code, undefined, false, false]);
    }
  });
  addEventListener("paste", event => {
    event.preventDefault();
    say("key", ["KeyV", event.clipboardData.getData("text/plain"), true, false]);
  });
  // Ctrl+W casts in the game, and closes the tab.
  addEventListener("beforeunload", event => playing && event.preventDefault());
  playing = true;

  resize();
  say("focus", document.hasFocus());
  if (document.hidden) say("hide", true);
  requestAnimationFrame(pads);
}

// The controller last touched.
let chosen, told = "";
const touched = () => navigator.getGamepads()[chosen];
function pads() {
  if (!playing) return;
  requestAnimationFrame(pads);
  const all = navigator.getGamepads().filter(pad => pad?.connected && pad.mapping === "standard");
  const used = pad => pad.buttons.some(b => b.pressed) || pad.axes.some(a => Math.abs(a) > 0.5);
  const mine = all.find(pad => pad.index === chosen);
  if (!mine || !used(mine)) chosen = all.find(used)?.index ?? mine?.index;
  const pad = all.find(pad => pad.index === chosen);
  const family = /054c/i.test(pad?.id) ? 1 : /057e/i.test(pad?.id) ? 2 : 0;
  const pressed = (b, i) => b.pressed || (i === 6 || i === 7) && b.value > 0.35;
  const buttons = pad?.buttons.slice(0, 16).reduce((all, b, i) => all | pressed(b, i) << i, 0) ?? 0;
  const now = [family, buttons, pad ? pad.axes.slice(0, 4) : []];
  if (told !== (told = JSON.stringify(now))) say("pad", now);
}

// The workers. Each pair that speaks has a line of its own: the game may be waiting.

// One that doesn't even start gives no message.
const broke = ({ message, filename, lineno }) =>
  message ? end("stopped", "crashed", `${message} ${filename}:${lineno}`) : end("offline", "offline", "worker");

let worker;
if (!navigator.gpu || !crossOriginIsolated)
  end("failed", "cant_run", navigator.gpu ? "not isolated" : "no WebGPU");
else {
  worker = run("play-worker");
  worker.onmessage = ({ data }) => asked[data.what](data);
  worker.onerror = broke;
  const sockets = new MessageChannel();
  const connections = run("play-socket");
  connections.onerror = broke;
  connections.postMessage({ port: sockets.port2 }, [sockets.port2]);
  const helpers = [0, 1].map(() => {
    const { port1, port2 } = new MessageChannel();
    const helper = run("play-worker");
    // The game goes on without.
    helper.onmessage = ({ data }) => {
      if (data.what === "failed") tellFault(data.offline ? "offline" : "helper_failed", data.how);
      if (data.what === "panicked") tellFault("helper_failed", data.how);
      if (data.what === "fault") asked.fault(data);
    };
    helper.onerror = ({ message }) => tellFault(message ? "helper_failed" : "offline", message ?? "helper");
    helper.postMessage({ files, help: port2 }, [port2]);
    return port1;
  });
  let kept = [];
  const keeps = (file, text) => kept = [...kept.filter(([name]) => name !== file), [file, text]];
  try {
    kept = Object.entries(localStorage)
      .filter(([name]) => name.startsWith(KEPT))
      .map(([name, text]) => [name.slice(KEPT.length), text]);
  } catch (error) {
    console.warn(error);
  }
  if (!kept.some(([file]) => file === "language")) keeps("language", document.documentElement.lang);
  // The game has the website's login and no other.
  const last = kept.find(([file]) => file === "account")?.[1].split("\n")[0];
  keeps("account", `${email ?? last ?? ""}\n${session ?? ""}\n`);
  [canvas.width, canvas.height] = size();
  const lent = canvas.transferControlToOffscreen();
  const ports = [sockets.port1, ...helpers];
  worker.postMessage(
    { files, canvas: lent, kept, web: location.origin, socket, ports },
    [lent, ...ports],
  );
}
