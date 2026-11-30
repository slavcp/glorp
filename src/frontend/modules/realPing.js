const setNodeText = Object.getOwnPropertyDescriptor(Node.prototype, "textContent").set;

class RealPing {
	constructor() {
		this.ingamePing = null;
		this.menuPing = null;
		this.interval = null;
		this.listener = null;

		window.glorp.settings.toggleRealPing = (enabled) => this.toggle(enabled);
		this.toggle(true);
	}

	applyPingDisplay(element) {
		if (!element) return;
		Object.defineProperty(element, "textContent", {
			set: () => {},
			configurable: true,
		});
	}

	async toggle(enabled) {
		[this.ingamePing, this.menuPing] = await Promise.all([
			waitForElement("#pingText"),
			waitForElement("#menuPingText"),
		]);
		if (enabled) {
			this.applyPingDisplay(this.ingamePing);
			this.applyPingDisplay(this.menuPing);
			if (!this.interval) {
				this.interval = setInterval(() => {
					window.chrome.webview.postMessage({ type: "ping" });
				}, 3000);
			}
			if (!this.listener) {
				this.listener = (event) => {
					const ping = event.data?.pingInfo;
					if (ping === undefined) return;
					if (this.ingamePing) setNodeText.call(this.ingamePing, ping);
					if (this.menuPing) setNodeText.call(this.menuPing, ping);
				};
				window.chrome.webview.addEventListener("message", this.listener);
			}
		} else {
			if (this.interval) {
				clearInterval(this.interval);
				this.interval = null;
			}
			if (this.listener) {
				window.chrome.webview.removeEventListener("message", this.listener);
				this.listener = null;
			}
			if (this.ingamePing) delete this.ingamePing.textContent;
			if (this.menuPing) delete this.menuPing.textContent;
		}
	}
}

new RealPing();
