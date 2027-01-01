// The guide's monsters and NPCs, standing as in the game: only those in view are drawn.
const { version } = document.currentScript.dataset;
// A guard stands in many cities, so a name can have many canvases.
const seen = new Set();
const FRAME_MS = 33;

const watch = new IntersectionObserver(entries => {
  for (const { target, isIntersecting } of entries) {
    if (isIntersecting) seen.add(target);
    else seen.delete(target);
  }
}, { rootMargin: "100px" });
for (const canvas of document.querySelectorAll("canvas[data-figure]")) watch.observe(canvas);

const worker = new Worker("/sheet-worker.js?" + version, { type: "module" });
let last = 0;
function next() {
  requestAnimationFrame(now => {
    if (!seen.size || now - last < FRAME_MS) return next();
    last = now;
    worker.postMessage({ names: [...new Set([...seen].map(canvas => canvas.dataset.figure))], now });
  });
}
worker.onmessage = ({ data: { name, picture, done } }) => {
  if (done) return next();
  for (const canvas of seen) {
    if (canvas.dataset.figure !== name) continue;
    if (picture) {
      const to = canvas.getContext("2d");
      to.clearRect(0, 0, canvas.width, canvas.height);
      to.drawImage(picture, 0, 0);
    } else {
      watch.unobserve(canvas);
      seen.delete(canvas);
    }
  }
  picture?.close();
};
worker.postMessage({ files: `${location.origin}/game/${version}/` });
