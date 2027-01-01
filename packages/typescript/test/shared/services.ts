/** The services module loaded from the build (`src/generated/wasm`), before a test replaces `fetch` with its recorded
 * answers */
import { servicesModule, setServicesUrl } from '../../src/services/module.ts';

export const loadServices = async (): Promise<void> => {
  setServicesUrl(new URL('../../src/generated/wasm/isard_services_bg.wasm', import.meta.url));
  await servicesModule();
};
