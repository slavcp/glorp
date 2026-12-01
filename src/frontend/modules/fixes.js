window.chrome.webview.postMessage({ type: "drag", value: true });
window.chrome.webview.postMessage({ type: "throttle", status: "menu" });

window.glorp.bindShoot = () => {
	window.changeCont("shoot", 1, undefined);
	const eventOptions = {
		key: "F20",
		code: "F20",
		keyCode: 131,
		which: 131,
		bubbles: true,
		cancelable: true,
	};
	window.dispatchEvent(new KeyboardEvent("keydown", eventOptions));
	window.dispatchEvent(new KeyboardEvent("keyup", eventOptions));
};
