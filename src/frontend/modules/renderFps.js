const setNodeText = Object.getOwnPropertyDescriptor(Node.prototype, "textContent").set;

class RenderFps {
	constructor() {
		this.ingameFPS = null;
		this.menuFPS = null;
		this.listener = null;
		this.gameFPS = null;
		window.glorp.settings.toggleRenderStats = (enabled) => this.toggle(enabled);
		this.toggle(true);
	}

	applyFpsDisplay(element) {
		if (!element) return;
		Object.defineProperty(element, "textContent", {
			set: (value) => {
				this.gameFPS = value;
			},
			configurable: true,
		});
	}

	async toggle(enabled) {
		[this.ingameFPS, this.menuFPS] = await Promise.all([waitForElement("#ingameFPS"), waitForElement("#menuFPS")]);

		if (enabled) {
			this.applyFpsDisplay(this.ingameFPS);
			this.applyFpsDisplay(this.menuFPS);

			if (!this.listener) {
				this.listener = (event) => {
					const fps = event.data?.fpsInfo;
					if (fps === undefined) return;

					const text = `${this.gameFPS ?? ""} ${fps}`.trim();
					if (this.ingameFPS) setNodeText.call(this.ingameFPS, text);
					if (this.menuFPS) setNodeText.call(this.menuFPS, text);
				};
				window.chrome.webview.addEventListener("message", this.listener);
			}
		} else {
			if (this.listener) {
				window.chrome.webview.removeEventListener("message", this.listener);
				this.listener = null;
			}
			if (this.ingameFPS) delete this.ingameFPS.textContent;
			if (this.menuFPS) delete this.menuFPS.textContent;
		}
	}
}

new RenderFps();
