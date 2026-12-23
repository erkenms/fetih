const sheet = document.querySelector(".sheet > img");
const width = Number(sheet.getAttribute("width"));
const height = Number(sheet.getAttribute("height"));
let active;

function hideTip() {
  if (active) active.hidden = true;
  active = null;
}

for (const part of document.querySelectorAll(".sheet [data-rect]")) {
  const [x, y, w, h] = part.dataset.rect.split(",").map(Number);
  Object.assign(part.style, {
    left: x / width * 100 + "%",
    top: y / height * 100 + "%",
    width: w / width * 100 + "%",
    height: h / height * 100 + "%",
  });
}

for (const slot of document.querySelectorAll(".sheet button")) {
  const tip = slot.querySelector("img");
  let px, py;
  function position() {
    if (active !== tip || !tip.naturalWidth) return;
    tip.hidden = false;
    const { width, height } = tip.getBoundingClientRect();
    const below = py + 42;
    const top = below + height < innerHeight ? below : py - height - 12;
    tip.style.left = Math.max(1, Math.min(px, innerWidth - width - 12)) + "px";
    tip.style.top = Math.max(1, Math.min(top, innerHeight - height - 1)) + "px";
  }
  tip.addEventListener("load", position);
  function show(x, y) {
    if (active !== tip) hideTip();
    active = tip;
    px = x;
    py = y;
    position();
  }
  function showAtSlot() {
    const rect = slot.getBoundingClientRect();
    show(rect.left, rect.top + rect.height / 2);
  }
  slot.addEventListener("pointermove", e => show(e.clientX, e.clientY));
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
