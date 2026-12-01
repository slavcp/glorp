let gameFPS = null;

const toggle = createPairedStatController({
	selectors: ["#ingameFPS", "#menuFPS"],
	onElementWrite: (value) => {
		gameFPS = value;
	},
	formatMessage: (event) => {
		const fps = event.data?.fpsInfo;
		return fps === undefined ? undefined : `${gameFPS ?? ""} ${fps}`.trim();
	},
});

window.glorp.settings.toggleRenderStats = toggle;
toggle(true);
