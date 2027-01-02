// What a graph says under the mouse.
for (const svg of document.querySelectorAll(".graph svg")) {
  const { said, left, right } = svg.dataset;
  const points = said.split("\n").map((line) => line.split("\t"));
  const here = svg.querySelector(".here");
  const output = svg.closest(".graph").querySelector("output");
  svg.addEventListener("pointermove", ({ clientX }) => {
    const box = svg.getBoundingClientRect();
    const step = (right - left) / points.length;
    const x = ((clientX - box.left) / box.width) * svg.viewBox.baseVal.width;
    const i = Math.min(points.length - 1, Math.max(0, Math.floor((x - left) / step)));
    const at = +left + (i + 0.5) * step;
    here.setAttribute("x1", at);
    here.setAttribute("x2", at);
    here.setAttribute("visibility", "visible");
    output.textContent = points[i].join("  ");
  });
  svg.addEventListener("pointerleave", () => {
    here.setAttribute("visibility", "hidden");
    output.textContent = "";
  });
}
