let interval = null;

const toggleDisplay = createPairedStatController({
	selectors: ["#pingText", "#menuPingText"],
	onElementWrite: () => {},
	formatMessage: (event) => event.data?.pingInfo,
});

const toggle = async (enabled) => {
	if (!enabled && interval) {
		clearInterval(interval);
		interval = null;
	}
	const active = await toggleDisplay(enabled);
	if (!active) return;

	if (enabled && !interval) {
		interval = setInterval(() => {
			window.chrome.webview.postMessage({ type: "ping" });
		}, 3000);
	}
};

window.glorp.settings.toggleRealPing = toggle;
toggle(true);
