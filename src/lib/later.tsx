import { useEffect, useState, type ComponentType } from "react";

/**
 * A component whose code is a chunk of its own, fetched the first time it is drawn, and drawn
 * as soon as it is in: nothing in its place meanwhile, as `<Suspense fallback={null}>` showed.
 *
 * Not `lazy` under Suspense: React 19 holds back showing any Suspense boundary's content for
 * 300 ms after the last fallback it put up anywhere in the window (FALLBACK_THROTTLE_MS, so
 * nested placeholders don't pop in one by one). A chunk read from the app's own files arrives in
 * a few milliseconds and then waited out the rest: each window opened about a quarter of a
 * second late (its first screen, and the panes Settings mounts as it opens, each put up a
 * fallback), and every sheet opened that much after its click. Drawn here as an ordinary state
 * change, the component shows in the frame after its code arrives.
 *
 * A chunk that cannot be read throws where the component is drawn, to the nearest error
 * boundary, as `lazy` did; it is asked for again when next drawn.
 */
export function later<P extends object>(load: () => Promise<ComponentType<P>>) {
  let got: ComponentType<P> | null = null;
  let loading: Promise<ComponentType<P>> | null = null;
  const fetch = () =>
    (loading ??= load().then(
      (c) => (got = c),
      (e: unknown) => {
        loading = null;
        throw e;
      },
    ));
  function Later(props: P) {
    const [state, setState] = useState<{ c: ComponentType<P> | null; e?: unknown }>(() => ({ c: got }));
    const ready = state.c ?? got;
    useEffect(() => {
      if (ready) return undefined;
      let live = true;
      fetch().then(
        (c) => live && setState({ c }),
        (e: unknown) => live && setState({ c: null, e }),
      );
      return () => {
        live = false;
      };
    }, [ready]);
    if (state.e) throw state.e;
    const Code = ready;
    return Code ? <Code {...props} /> : null;
  }
  /** The code asked for ahead of its first use. */
  Later.fetch = fetch;
  return Later;
}
