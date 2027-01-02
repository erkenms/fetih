const box = document.querySelector(".sheet");
const page = box.querySelector("canvas");
let active;

function hideTip() {
  if (active) active.hidden = true;
  active = null;
}

function show(canvas, picture) {
  if (canvas.width !== picture.width) canvas.width = picture.width;
  if (canvas.height !== picture.height) canvas.height = picture.height;
  canvas.style.width = picture.width / 2 + "px";
  canvas.getContext("bitmaprenderer").transferFromImageBitmap(picture);
}

function addItem(name, [x, y, w, h], picture) {
  const slot = document.createElement("button");
  slot.setAttribute("aria-label", name);
  const [width, height] = [page.width / 2, page.height / 2];
  Object.assign(slot.style, {
    left: x / width * 100 + "%",
    top: y / height * 100 + "%",
    width: w / width * 100 + "%",
    height: h / height * 100 + "%",
  });
  const tip = document.createElement("canvas");
  tip.hidden = true;
  show(tip, picture);
  slot.append(tip);
  box.append(slot);
  function showAt(px, py) {
    if (active !== tip) hideTip();
    active = tip;
    tip.hidden = false;
    const { width, height } = tip.getBoundingClientRect();
    const below = py + 42;
    const foot = document.querySelector("footer").getBoundingClientRect().top;
    const top = below + height < Math.min(innerHeight, foot) ? below : py - height - 12;
    tip.style.left = Math.max(1, Math.min(px, innerWidth - width - 12)) + "px";
    tip.style.top = Math.max(1, Math.min(top, innerHeight - height - 1)) + "px";
  }
  function showAtSlot() {
    const rect = slot.getBoundingClientRect();
    showAt(rect.left, rect.top + rect.height / 2);
  }
  slot.addEventListener("pointermove", e => showAt(e.clientX, e.clientY));
  slot.addEventListener("pointerleave", e => {
    if (e.pointerType !== "touch") hideTip();
  });
  slot.addEventListener("focus", showAtSlot);
  slot.addEventListener("blur", hideTip);
  slot.addEventListener("click", showAtSlot);
}
document.addEventListener("pointerdown", e => {
  if (!e.target.closest(".sheet button")) hideTip();
});
document.addEventListener("keydown", e => {
  if (e.key === "Escape") hideTip();
});
window.addEventListener("scroll", hideTip);
window.addEventListener("resize", hideTip);

// The figure moves while it is seen: the next picture is asked for once the last one came.
const { version, hero, bag } = box.dataset;
const worker = new Worker("/sheet-worker.js?" + version, { type: "module" });
let begun;
function next() {
  requestAnimationFrame(now => {
    const { top, bottom } = page.getBoundingClientRect();
    if (bottom < 0 || top > innerHeight) return next();
    worker.postMessage(now - (begun ??= now));
  });
}
worker.onmessage = ({ data }) => {
  if (data.failed) box.classList.add("failed");
  if (data.picture) {
    show(page, data.picture);
    box.classList.add("drawn");
  }
  if (data.tip) addItem(data.name, data.rect, data.tip);
  if (data.ready || begun !== undefined) next();
};
worker.onerror = () => box.classList.add("failed");
worker.postMessage({ files: `${location.origin}/game/${version}/`, hero, bag, lang: document.documentElement.lang });
