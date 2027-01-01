// Holds the game's connections, so that the game may wait for an answer: what comes goes into
// memory they share, a ring of bytes behind four numbers.
const WRITTEN = 0, READ = 1, STATE = 2, BELL = 3;
// The server ends a connection silent for 60 seconds; in ms.
const QUIET = 10000;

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
  // What came and has no room yet: the game may stand still for minutes.
  const late = [];
  let over = false, pouring;
  function pour() {
    pouring = undefined;
    while (late.length && Atomics.load(head, STATE) !== 2) {
      const [written, read] = [Atomics.load(head, WRITTEN), Atomics.load(head, READ)];
      const room = ring.length - ((written - read) | 0);
      if (!room) return pouring = setTimeout(pour, 10);
      const at = written & (ring.length - 1);
      const now = late[0].subarray(0, Math.min(room, ring.length - at));
      ring.set(now, at);
      Atomics.store(head, WRITTEN, (written + now.length) | 0);
      ringBell();
      if (now.length === late[0].length) late.shift();
      else late[0] = late[0].subarray(now.length);
    }
    if (over) become(2);
  }
  socket.onmessage = ({ data }) => {
    late.push(new Uint8Array(data));
    if (!pouring) pour();
  };
  let said = 0, keeping;
  const send = bytes => {
    if (socket.readyState !== 1) return;
    socket.send(bytes);
    said = performance.now();
  };
  socket.onclose = () => {
    clearInterval(keeping);
    over = true;
    if (!pouring) pour();
  };
  port.onmessage = ({ data }) => {
    if (data?.keep) {
      if (!over) keeping = setInterval(() => performance.now() - said > QUIET && send(data.keep), QUIET);
    } else if (data) send(data);
    else {
      clearInterval(keeping);
      socket.close();
      port.close();
    }
  };
}
