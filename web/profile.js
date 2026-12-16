const sheet = document.querySelector(".sheet > img");
const width = Number(sheet.getAttribute("width"));
const height = Number(sheet.getAttribute("height"));
let active;

function hideTip() {
  if (active) active.hidden = true;
  active = null;
}

for (const slot of document.querySelectorAll(".sheet button")) {
  const [x, y, w, h] = slot.dataset.rect.split(",").map(Number);
  Object.assign(slot.style, {
    left: x / width * 100 + "%",
    top: y / height * 100 + "%",
    width: w / width * 100 + "%",
    height: h / height * 100 + "%",
  });

  const tip = slot.querySelector("img");
  function show(px, py) {
    if (active !== tip) hideTip();
    active = tip;
    tip.hidden = false;
    tip.style.left = Math.max(1, Math.min(px, innerWidth - tip.width - 12)) + "px";
    tip.style.top = Math.max(1, Math.min(py + 42, innerHeight - tip.height - 1)) + "px";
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
