// A small DevTools client for the screenshot scripts: headless Chrome draws the
// demo files, and WebView2 lets the running app be driven and captured.
export const wait = (ms) => new Promise((done) => setTimeout(done, ms));

/** The pages a browser with a debugging port has open, once there are `count`. */
export async function pageTargets(port, count) {
  let pages = [];
  for (let attempt = 0; attempt < 150; attempt++) {
    pages = await fetch(`http://127.0.0.1:${port}/json`)
      .then((response) => response.json())
      .then((targets) => targets.filter((target) => target.type === 'page'))
      .catch(() => []);
    if (pages.length >= count) return pages;
    await wait(200);
  }
  throw new Error(`Port ${port} has ${pages.length} pages, not ${count}`);
}

export async function connect(target) {
  const socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((done, failed) => {
    socket.onopen = done;
    socket.onerror = failed;
  });
  let id = 0;
  const pending = new Map();
  socket.onmessage = ({ data }) => {
    const message = JSON.parse(data);
    pending.get(message.id)?.(message);
    pending.delete(message.id);
  };
  const send = async (method, params = {}) => {
    const reply = await new Promise((done) => {
      pending.set(++id, done);
      socket.send(JSON.stringify({ id, method, params }));
    });
    if (reply.error) throw new Error(`${method}: ${reply.error.message}`);
    return reply.result;
  };
  // Fails loudly, so a renamed button does not end in a wrong picture.
  const run = async (expression) => {
    const { result, exceptionDetails } = await send('Runtime.evaluate', {
      expression,
      returnByValue: true,
      awaitPromise: true,
    });
    if (exceptionDetails)
      throw new Error(
        `${exceptionDetails.exception?.description}\nin ${expression}`,
      );
    return result.value;
  };
  return { send, run, close: () => socket.close() };
}
