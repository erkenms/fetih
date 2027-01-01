// Holds the game's connections, so that the game may wait for an answer: what comes goes into
// memory they share, a ring of bytes behind four numbers.
const WRITTEN = 0, READ = 1, STATE = 2, BELL = 3;
// Cloudflare ends a connection on which nothing was said for 100 s, as while a hero is chosen. The
// server takes an empty message for no more than that, and only 40 of them together.
const QUIET = 45000;

onmessage = ({ data: { port } }) => {
  port.onmessage = connect;
};

function connect({ data: { url, shared, port } }) {
  const head = new Int32Array(shared, 0, 4);
  const ring = new Uint8Array(shared, 16);
  const ringBell = () => {
    Atomics.add(head, BELL, 1);
    Atomics.notify(head, BELL);
  };
  const become = state => {
    Atomics.store(head, STATE, state);
    ringBell();
  };
  let socket;
  try {
    socket = new WebSocket(url);
  } catch {
    return become(2);
  }
  socket.binaryType = "arraybuffer";
  socket.onopen = () => become(1);
  const still = setInterval(() => socket.readyState === 1 && socket.send(new Uint8Array()), QUIET);
  socket.onclose = () => {
    clearInterval(still);
    become(2);
  };
  socket.onmessage = ({ data }) => {
    let bytes = new Uint8Array(data);
    while (bytes.length && Atomics.load(head, STATE) !== 2) {
      const [written, read] = [Atomics.load(head, WRITTEN), Atomics.load(head, READ)];
      const room = ring.length - ((written - read) | 0);
      if (!room) {
        if (Atomics.wait(head, READ, read, 60000) === "timed-out") return socket.close();
        continue;
      }
      const at = written & (ring.length - 1);
      const now = bytes.subarray(0, Math.min(room, ring.length - at));
      ring.set(now, at);
      Atomics.store(head, WRITTEN, (written + now.length) | 0);
      ringBell();
      bytes = bytes.subarray(now.length);
    }
  };
  port.onmessage = ({ data }) => {
    if (data) {
      if (socket.readyState === 1) socket.send(data);
    } else {
      socket.close();
      port.close();
    }
  };
}
