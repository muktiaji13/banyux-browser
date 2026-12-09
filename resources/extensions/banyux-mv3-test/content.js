// SPDX-License-Identifier: GPL-3.0-or-later
(() => {
  document.documentElement.setAttribute("data-banyux-mv3-content", "active");
  try {
    chrome.runtime.sendMessage({ type: "BANYUX_MV3_PING" }, (resp) => {
      if (resp && resp.ok) {
        document.documentElement.setAttribute("data-banyux-mv3-sw", "active");
        document.documentElement.setAttribute(
          "data-banyux-mv3-apis",
          JSON.stringify(resp)
        );
      }
    });
  } catch (_err) {
    document.documentElement.setAttribute("data-banyux-mv3-sw", "error");
  }
})();
