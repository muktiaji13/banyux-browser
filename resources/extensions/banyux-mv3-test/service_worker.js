// SPDX-License-Identifier: GPL-3.0-or-later
chrome.runtime.onInstalled.addListener(() => {
  chrome.storage.local.set({ banyux_mv3_sw_ready: true, sw_version: "0.1.0" });
});

chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
  if (msg && msg.type === "BANYUX_MV3_PING") {
    chrome.storage.local.set({ banyux_mv3_ping_ok: true }, () => {
      chrome.storage.local.get(["banyux_mv3_ping_ok"], (items) => {
        sendResponse({
          ok: Boolean(items && items.banyux_mv3_ping_ok),
          has_tabs_api: typeof chrome.tabs === "object",
          has_action_api: typeof chrome.action === "object",
          has_scripting_api: typeof chrome.scripting === "object",
          has_dnr_api: typeof chrome.declarativeNetRequest === "object"
        });
      });
    });
    return true;
  }
  return false;
});
