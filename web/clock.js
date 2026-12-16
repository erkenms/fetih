const clock = document.querySelector("time");
const istanbul = new Intl.DateTimeFormat("tr-TR", {
  timeZone: "Europe/Istanbul",
  hour: "2-digit",
  minute: "2-digit",
});

const start = performance.now();
const server = Number(clock.dataset.now);

function showTime() {
  clock.textContent = istanbul.format(server + performance.now() - start);
}

showTime();
setInterval(showTime, 1000);
