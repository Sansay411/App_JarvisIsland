export function manageOverlayListeners(registrations: Promise<() => void>[]) {
  let disposed = false;
  const cleanups: Array<() => void> = [];
  const ready = Promise.allSettled(
    registrations.map((registration) =>
      registration.then((cleanup) => {
        if (disposed) cleanup();
        else cleanups.push(cleanup);
      }),
    ),
  );
  return {
    ready,
    dispose() {
      disposed = true;
      cleanups.splice(0).forEach((cleanup) => cleanup());
    },
  };
}
