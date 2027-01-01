// The game's own window of an item, beside the mouse on its picture.
{
  const { version } = document.currentScript.dataset;
  const pictures = new Map();
  const tip = document.createElement("canvas");
  tip.className = "tip";
  tip.hidden = true;
  document.body.append(tip);
  let worker;
  let over;
  let at;

  // The item that a part of the page stands for.
  function itemOf(part) {
    const spot = part.closest?.("[data-item], .guide :is(a, li, td, h3)");
    if (!spot) return;
    if (spot.dataset.item) return +spot.dataset.item;
    const own = spot.querySelector(":scope > img, :scope > a > img");
    // A link may stand beside its picture, or have none and only lead to an item.
    const picture = own ?? spot.closest("td, h3")?.querySelector(":scope > img");
    const id = picture?.getAttribute("src").match(/^\/item\/(\d+)\.png$/)?.[1];
    return +(id ?? spot.hash?.match(/^#i(\d+)$/)?.[1]) || undefined;
  }

  function ask(id) {
    if (!worker) {
      const asked = new Worker("/sheet-worker.js?" + version, { type: "module" });
      asked.onmessage = ({ data }) => {
        if (data.ready) {
          worker.ready = true;
          if (over) ask(over);
        }
        if (!data.picture) return;
        pictures.set(data.id, data.picture);
        if (data.id === over) show();
      };
      worker = asked;
      const lang = document.documentElement.lang;
      asked.postMessage({ files: `${location.origin}/game/${version}/`, items: true, lang });
    } else if (worker.ready && !pictures.has(id)) {
      pictures.set(id, null);
      worker.postMessage(id);
    }
  }

  function show() {
    const picture = pictures.get(over);
    tip.hidden = !picture;
    if (!picture) return;
    if (tip.item !== over) {
      [tip.width, tip.height, tip.item] = [picture.width, picture.height, over];
      tip.style.width = picture.width / 2 + "px";
      tip.getContext("2d").drawImage(picture, 0, 0);
    }
    const { width, height } = tip.getBoundingClientRect();
    const below = at.y + 24;
    const top = below + height < innerHeight ? below : at.y - height - 12;
    tip.style.left = Math.max(1, Math.min(at.x + 12, innerWidth - width - 12)) + "px";
    tip.style.top = Math.max(1, top) + "px";
  }

  function leave() {
    over = undefined;
    tip.hidden = true;
  }

  document.addEventListener("pointermove", e => {
    if (e.pointerType === "touch") return;
    at = { x: e.clientX, y: e.clientY };
    const id = itemOf(e.target);
    if (!id) return leave();
    if (id !== over) {
      over = id;
      ask(id);
    }
    show();
  });
  document.addEventListener("pointerleave", leave);
  window.addEventListener("scroll", leave);
}
