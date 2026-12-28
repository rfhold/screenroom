import { initializeTelemetry } from './lib/core/telemetry';
import { receivePair } from './lib/core/pairing';

export const init = () => {
  if (location.hash.startsWith('#pair=')) {
    const url = new URL(location.href);
    // The router is not initialized yet. Keep its existing history metadata intact.
    History.prototype.replaceState.call(history, history.state, '', url.pathname + url.search);
    if (!url.search) receivePair(url);
  }
  if (location.pathname !== '/signin') initializeTelemetry();
};
