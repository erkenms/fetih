const clock = document.querySelector("time");
const istanbul = new Intl.DateTimeFormat("tr-TR", {
  timeZone: "Europe/Istanbul",
  hour: "2-digit",
  minute: "2-digit",
});

function showTime() {
  clock.textContent = istanbul.format(new Date());
}

showTime();
setInterval(showTime, 1000);
