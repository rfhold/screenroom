import { initializeTelemetry } from './lib/core/telemetry';

export const init = () => {
  if (location.pathname !== '/signin') initializeTelemetry();
};
