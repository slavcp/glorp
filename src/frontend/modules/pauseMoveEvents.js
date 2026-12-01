const MOVE_EVENTS = new Set(["pointermove", "mousemove"]);
const nativeAdd = EventTarget.prototype.addEventListener;
const nativeRemove = EventTarget.prototype.removeEventListener;

let moveListeners = [];
let rawListeners = [];
let paused = false;

const getCapture = (options) => (typeof options === "boolean" ? options : Boolean(options?.capture));

function hasRawListener() {
	const lockEl = document.pointerLockElement;
	return rawListeners.some((entry) => {
		const target = entry.targetRef.deref();
		return target === lockEl || target === document || target === window;
	});
}

function sameEntry(entry, target, type, listener, capture) {
	return (
		entry.targetRef.deref() === target &&
		entry.type === type &&
		entry.listener === listener &&
		entry.capture === capture
	);
}

EventTarget.prototype.addEventListener = function (type, listener, options) {
	const isMove = MOVE_EVENTS.has(type);
	const isRaw = type === "pointerrawupdate";
	const isCallable = typeof listener === "function" || typeof listener?.handleEvent === "function";

	if (
		!(isMove || isRaw) ||
		!(this instanceof EventTarget) ||
		!isCallable ||
		options?.once ||
		options?.signal?.aborted
	) {
		return nativeAdd.call(this, type, listener, options);
	}

	const capture = getCapture(options);
	const targetRef = new WeakRef(this);
	const list = isRaw ? rawListeners : moveListeners;

	if (!list.some((entry) => sameEntry(entry, this, type, listener, capture))) {
		const signal = options?.signal;
		list.push({ targetRef, type, listener, options, capture, signal });
		if (signal) {
			nativeAdd.call(signal, "abort", () => targetRef.deref()?.removeEventListener(type, listener, options), {
				once: true,
			});
		}
	}

	if (isRaw || !paused) return nativeAdd.call(this, type, listener, options);
};

EventTarget.prototype.removeEventListener = function (type, listener, options) {
	if (this instanceof EventTarget && (MOVE_EVENTS.has(type) || type === "pointerrawupdate")) {
		const capture = getCapture(options);
		const isRaw = type === "pointerrawupdate";
		const keep = (entry) => entry.targetRef.deref() && !sameEntry(entry, this, type, listener, capture);

		if (isRaw) {
			rawListeners = rawListeners.filter(keep);
			if (paused && !hasRawListener()) setMoveListenersPaused(false);
		} else {
			moveListeners = moveListeners.filter(keep);
		}
	}
	return nativeRemove.call(this, type, listener, options);
};

export function setMoveListenersPaused(shouldPause) {
	const next = Boolean(shouldPause) && hasRawListener();
	if (next === paused) return;
	paused = next;

	moveListeners = moveListeners.filter((entry) => {
		const target = entry.targetRef.deref();
		if (!target) return false;

		if (paused) nativeRemove.call(target, entry.type, entry.listener, entry.capture);
		else if (!entry.signal?.aborted) nativeAdd.call(target, entry.type, entry.listener, entry.options);
		return true;
	});
}
