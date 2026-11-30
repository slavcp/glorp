const nativeRAF = window.requestAnimationFrame;
let nextFrameTime = performance.now();
let lastFrameTs = -1;
let pacedFrameTs = 0;

window.requestAnimationFrame = function (callback) {
	return nativeRAF(function (timestamp) {
		const targetFps = window.glorp?.settings?.data?.gameFpsLimit ?? 0;

		if (targetFps > 0) {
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
			return;
		}

		lastFrameTs = -1;
		nextFrameTime = performance.now();
		callback(timestamp);
	});
};
