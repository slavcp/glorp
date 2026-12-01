const nativeRAF = window.requestAnimationFrame;
let nextFrameTime = performance.now();
let lastFrameTs = -1;
let pacedFrameTs = 0;
let targetFps = 0;

function limitedRAF(callback) {
	return nativeRAF(function (timestamp) {
		if (timestamp === lastFrameTs) {
			callback(pacedFrameTs);
			return;
		}

		const targetInterval = 1000 / targetFps;

		while (performance.now() < nextFrameTime) {}

		const now = Math.max(timestamp, performance.now());
		nextFrameTime = now - nextFrameTime > targetInterval ? now + targetInterval : nextFrameTime + targetInterval;
		lastFrameTs = timestamp;
		pacedFrameTs = now;
		callback(now);
	});
}

function updateFpsLimit(fps) {
	targetFps = Number(fps) || 0;
	lastFrameTs = -1;
	nextFrameTime = performance.now();
	window.requestAnimationFrame = targetFps > 0 ? limitedRAF : nativeRAF;
}

Promise.resolve(window.glorp).then((glorp) => {
	if (!glorp?.settings) return;
	glorp.settings.toggleGameFpsLimit = updateFpsLimit;
	updateFpsLimit(glorp.settings.data?.gameFpsLimit);
});
