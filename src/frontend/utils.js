const setNodeText = Object.getOwnPropertyDescriptor(Node.prototype, "textContent").set;

window.hook = (target, method, wrapper) => {
	const host = target.prototype ?? target;
	const original = host?.[method];
	if (typeof original !== "function") return;

	host[method] = function (...args) {
		if (wrapper.length < 2) {
			wrapper.call(this, args);
			return original.apply(this, args);
		}
		return wrapper.call(this, args, original);
	};
};

window.waitForElement = (selector) => {
	return new Promise((resolve) => {
		const existing = document.querySelector(selector);
		if (existing) return resolve(existing);

		const observer = new MutationObserver(() => {
			const match = document.querySelector(selector);
			if (match) {
				resolve(match);
				observer.disconnect();
			}
		});
		observer.observe(document.body, { childList: true, subtree: true });
	});
};

window.checkCompMode = () => Boolean(document.querySelector(".cmpTmHed"));

window.setStyle = (id, cssSource, enabled) => {
	if (!enabled) {
		document.getElementById(id)?.remove();
		return;
	}
	if (document.getElementById(id)) return;

	const apply = (css) => {
		if (document.getElementById(id)) return;
		const style = document.createElement("style");
		style.id = id;
		style.textContent = css;
		document.head.append(style);
	};

	if (typeof cssSource === "function") cssSource().then((m) => apply(m.default));
	else apply(cssSource);
};

window.createPairedStatController = ({ selectors, onElementWrite, formatMessage }) => {
	let elements = [];
	let listener = null;
	let desiredState = false;

	return async (enabled) => {
		desiredState = enabled;
		elements = await Promise.all(selectors.map(waitForElement));
		if (desiredState !== enabled) return false;

		if (enabled) {
			for (const el of elements) {
				if (!el) continue;
				Object.defineProperty(el, "textContent", {
					set: onElementWrite,
					configurable: true,
				});
			}

			if (!listener) {
				listener = (event) => {
					const text = formatMessage(event);
					if (text === undefined) return;
					for (const el of elements) {
						if (el) setNodeText.call(el, text);
					}
				};
				window.chrome.webview.addEventListener("message", listener);
			}
		} else {
			if (listener) {
				window.chrome.webview.removeEventListener("message", listener);
				listener = null;
			}
			for (const el of elements) {
				if (el) delete el.textContent;
			}
		}
		return true;
	};
};

window.onCompGameReady = (callback) => {
	if (window.checkCompMode()) {
		callback();
		return () => {};
	}

	const listener = (event) => {
		if (event.data?.type !== "game-updated") return;
		setTimeout(() => {
			if (window.checkCompMode()) {
				window.chrome.webview.removeEventListener("message", listener);
				callback();
			}
		}, 2000);
	};

	window.chrome.webview.addEventListener("message", listener);
	return () => window.chrome.webview.removeEventListener("message", listener);
};
