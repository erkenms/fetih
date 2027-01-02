// A hero's skill tree, which can be dragged and zoomed as in the game.
const box = document.querySelector(".tree");
const [page, tip] = box.querySelectorAll("canvas");
const size = [page.clientWidth, page.clientHeight];
const away = [-100, -100];
let [at, by, zoom] = [away, [0, 0], 1];
let mouse = [0, 0];

function show(canvas, picture) {
  if (canvas.width !== picture.width) canvas.width = picture.width;
  if (canvas.height !== picture.height) canvas.height = picture.height;
  canvas.getContext("bitmaprenderer").transferFromImageBitmap(picture);
}

function place() {
  const { width, height } = tip.getBoundingClientRect();
  const [x, y] = mouse;
  tip.style.left = Math.max(1, Math.min(x, innerWidth - width - 12)) + "px";
  tip.style.top = (y + 32 + height < innerHeight ? y + 32 : Math.max(1, y - height - 12)) + "px";
}

page.addEventListener("pointerdown", e => page.setPointerCapture(e.pointerId));
page.addEventListener("pointermove", e => {
  const rect = page.getBoundingClientRect();
  mouse = [e.clientX, e.clientY];
  at = [e.clientX - rect.left, e.clientY - rect.top];
  if (e.buttons) by = [by[0] + e.movementX, by[1] + e.movementY];
  if (!tip.hidden) place();
});
page.addEventListener("pointerleave", () => at = away);
page.addEventListener("wheel", e => {
  e.preventDefault();
  zoom *= 1.15 ** (-e.deltaY / 100);
}, { passive: false });

const { version, hero } = box.dataset;
const worker = new Worker("/sheet-worker.js?" + version, { type: "module" });
let begun;
function ask(now) {
  worker.postMessage({ now: now - (begun ??= now), at, by, zoom });
  [by, zoom] = [[0, 0], 1];
}
// The next picture is asked for once the last one came, and only while it is seen.
function next() {
  requestAnimationFrame(now => {
    const { top, bottom } = page.getBoundingClientRect();
    if (bottom < 0 || top > innerHeight) next();
    else ask(now);
  });
}
worker.onmessage = ({ data }) => {
  if (data.failed) box.classList.add("failed");
  if (data.picture) {
    show(page, data.picture);
    box.classList.add("drawn");
  }
  if ("tip" in data) {
    tip.hidden = !data.tip;
    if (data.tip) {
      show(tip, data.tip);
      tip.style.width = tip.width / 2 + "px";
      place();
    }
  }
  if (data.done) begun === undefined ? ask(performance.now()) : next();
};
worker.onerror = () => box.classList.add("failed");
worker.postMessage({ files: `${location.origin}/game/${version}/`, hero, tree: size, lang: document.documentElement.lang });
