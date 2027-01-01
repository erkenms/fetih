// The game's files, as a worker reads them for the game's own code (`tq::Vfs::web`).
let files;
// What was fetched ahead; `undefined` for what there is not.
const held = new Map();

export function filesAt(address) {
  files = address;
}

const address = path => files + encodeURI(path) + ".bin";
// The website sends only so many big files at once, and is away while it is published.
const busy = status => status === 429 || status >= 502;
// A map's picture is of a thousand files, each a thread of the website's.
const TOGETHER = 32;
const rest = ms => new Promise(done => setTimeout(done, ms));

export async function fetchAll(paths, priority = "auto", most = 20) {
  const left = paths.filter(path => !held.has(path));
  await Promise.all(Array.from({ length: Math.min(left.length, TOGETHER) }, async () => {
    while (left.length) await fetchOne(left.shift(), priority, most);
  }));
}

async function fetchOne(path, priority, most) {
  for (let tries = 1; tries <= most; tries++) {
    const answer = await fetch(address(path), { priority }).catch(() => undefined);
    if (answer?.ok) {
      const bytes = await answer.arrayBuffer().catch(() => undefined);
      if (bytes) return held.set(path, new Uint8Array(bytes));
    } else if (answer?.status === 404) return held.set(path, undefined);
    else if (answer && !busy(answer.status)) return;
    await rest(Math.min(500 * tries, 5000));
  }
}

// The page shows that the game stands still for a file (`play.js`).
let waits = false;
function wait(on) {
  if (waits !== on && globalThis.crossOriginIsolated) postMessage({ what: "waits", how: waits = on });
}
export const waited = () => wait(false);

// Waits for it as long as it takes: the game can't do without.
globalThis.ask = path => {
  if (held.has(path)) return held.get(path);
  wait(true);
  for (let tries = 1; ; tries++) {
    const request = new XMLHttpRequest();
    try {
      request.open("GET", address(path), false);
      // For a line that went dead; each time longer, for one that is only slow.
      request.timeout = 120000 * tries;
      request.responseType = "arraybuffer";
      request.send();
    } catch {}
    if (request.status === 200) return new Uint8Array(request.response);
    if (request.status === 404) held.set(path, undefined);
    if (request.status && !busy(request.status)) return;
    if (!globalThis.crossOriginIsolated) return;
    Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 500);
  }
};

// What was read is kept inside the program, but not that there is no such file.
export function letGo() {
  for (const [path, bytes] of held) if (bytes && !near.has(path)) held.delete(path);
}

// Fetches the textures the program asked for, however long it takes: the game would stop for
// one that isn't here, and do without it from then on.
export async function fetchTextures(paths) {
  const names = paths.map(path => path.toLowerCase().replaceAll("\\", "/"));
  await fetchAll(names.map(name => "copy/" + name), "auto", Infinity);
  const plain = names.filter(name => !held.get("copy/" + name));
  await fetchAll(plain.map(name => "file/" + name), "auto", Infinity);
}

// The program `name`, started; `came` hears how many of its bytes are here.
// Three workers ask for it together, and one of them may be cut short.
export async function program(name, came) {
  for (let tries = 1; ; tries++) {
    try {
      return await started(name, came);
    } catch (error) {
      // What `fetch` and `import` throw when it doesn't come.
      if (!(error instanceof TypeError || error instanceof Offline)) throw error;
      if (tries === 5) throw new Offline(String(error));
      await rest(1000 * tries);
    }
  }
}

export class Offline extends Error {}

async function started(name, came) {
  const made = await import(files + name + ".js");
  const code = await fetch(files + name + "_bg.wasm.bin");
  if (!code.ok) throw new Offline(`${name}: ${code.status}`);
  let bytes = 0;
  if (came) code.clone().body
    .pipeTo(new WritableStream({ write: part => came(bytes += part.length) }))
    .catch(() => {});
  await made.default({ module_or_path: code });
  return made;
}

// What the game will want soon, fetched while it plays and held until it is elsewhere: to ask for
// one that isn't here stops the game for as long as it takes to come.
const near = new Set();
let wanted = [], runners = 0;

export function hold(path, bytes) {
  near.add(path);
  held.set(path, bytes);
}

// Fetches `paths` beside all else, in their order; `instead` of those before, or after them.
export function keepNear(paths, instead) {
  const names = paths.map(path => path.toLowerCase().replaceAll("\\", "/"));
  if (instead) {
    const now = new Set(names.flatMap(name => ["copy/" + name, "file/" + name]));
    for (const path of near) if (!now.has(path)) near.delete(path);
    wanted = [];
  }
  wanted.push(...names);
  // An old connection takes six at once, and the game's pictures come first.
  const [{ nextHopProtocol } = {}] = performance.getEntriesByType("resource");
  const most = /^h[23]/.test(nextHopProtocol) ? 12 : 3;
  for (; runners < most && wanted.length; runners++) runNear();
}

async function runNear() {
  while (wanted.length) {
    const name = wanted.shift();
    if (!/\.(dds|tga|png)$/.test(name) || !await comes("copy/" + name)) await comes("file/" + name);
  }
  runners--;
}

// Whether there is such a file, here now.
async function comes(path) {
  near.add(path);
  await fetchAll([path]);
  return !!held.get(path);
}
