/**
 * Safe credential & preference storage helpers backed by OS keychain IPC.
 */

import { storeClear, storeDelete, storeGet, storeSet } from '../shared/config';

export const storage = {
  get: storeGet,
  set: storeSet,
  remove: storeDelete,
  clear: storeClear,
};
