import matchFoundSound from "./matchFound.mp3";

const MAPS = {
	sandstorm_v3: { url: "https://assets.krunker.io/img/maps/map_2.png", number: 2 },
	undergrowth: { url: "https://assets.krunker.io/img/maps/map_4.png", number: 4 },
	industry: { url: "https://assets.krunker.io/img/maps/map_11.png", number: 11 },
	site: { url: "https://assets.krunker.io/img/maps/map_14.png", number: 14 },
	bureau: { url: "https://assets.krunker.io/img/maps/map_17.png", number: 17 },
	burg_new: { url: "https://assets.krunker.io/img/maps/map_0.png", number: 0 },
	eterno_sim: { url: "https://assets.krunker.io/img/maps/map_39.png", number: 39 },
	frontier: { url: "https://assets.krunker.io/img/maps/map_42.png", number: 42 },
};

const REGION_NAMES = {
	na: "North America",
	eu: "Europe",
	as: "Asia",
};

function formatTime(seconds) {
	const h = String(Math.floor(seconds / 3600)).padStart(2, "0");
	const m = String(Math.floor((seconds % 3600) / 60)).padStart(2, "0");
	const s = String(Math.floor(seconds % 60)).padStart(2, "0");
	return `${h}:${m}:${s}`;
}

const { info } = window;

let isQueued = false;
let queueStartTime = null;
let queueInterval = null;
let countdownInterval = null;
let cooldownTimeout = null;
let queueConnection = null;
let isConnecting = false;
let audioContext = null;
let notificationBuffer = null;
let currentSource = null;
let audioInitialized = false;
const selectedMaps = new Set();

const queueStatus = document.querySelector("#queueStatus");
const statusArea = document.querySelector("#statusArea");
const queueTimerDisplay = document.querySelector("#queueTimerDisplay");
const regionSelectors = document.querySelector("#regionCheckboxes");
const matchPopupOverlay = document.querySelector("#matchPopupOverlay");
const countdownTimer = document.querySelector("#countDownTimer");
const foundRegion = document.querySelector("#foundRegion");
const mapSelectorButton = document.querySelector("#mapSelectorButton");
const mapSelectorOverlay = document.querySelector("#mapSelectorOverlay");
const closeMapSelectorButton = document.querySelector("#closeMapSelector");
const mapGrid = document.querySelector("#mapGrid");
const queueButton = document.querySelector("#queueButton");
const closeButton = document.querySelector("#closeButton");

function getLocalStorage() {
	try {
		return (!window.opener?.closed && window.opener?.localStorage) || window.localStorage;
	} catch (e) {
		console.error("Failed to access localStorage:", e);
		return window.localStorage;
	}
}

function saveSettings() {
	const storage = getLocalStorage();
	if (!storage) return;

	const selectedRegions = Array.from(document.querySelectorAll("#regionCheckboxes input:checked")).map((cb) => cb.id);
	storage.setItem("queue_selectedRegions", JSON.stringify(selectedRegions));
	storage.setItem("queue_newSelectedMaps", JSON.stringify(Array.from(selectedMaps)));
}

function loadSettings() {
	const storage = getLocalStorage();
	if (!storage) return;

	const savedRegions = storage.getItem("queue_selectedRegions");
	if (savedRegions) {
		for (const regionId of JSON.parse(savedRegions)) {
			const checkbox = document.getElementById(regionId);
			if (checkbox) checkbox.checked = true;
		}
	}

	const savedMaps = storage.getItem("queue_newSelectedMaps");
	if (savedMaps) {
		selectedMaps.clear();
		for (const number of JSON.parse(savedMaps)) {
			selectedMaps.add(number);
		}
	}
}

function resetQueueUI() {
	isQueued = false;
	isConnecting = false;
	clearInterval(queueInterval);
	queueInterval = null;
	queueButton.textContent = "Start Queue";
	queueButton.classList.remove("in-queue");
	queueStatus.textContent = "Ready";
	queueStatus.classList.remove("active");
	statusArea.classList.remove("active");
	queueTimerDisplay.textContent = "00:00:00";
	queueButton.disabled = false;
}

async function initializeAudio() {
	try {
		audioContext = new window.AudioContext();
		if (audioContext.state === "suspended") await audioContext.resume();
		notificationBuffer = await audioContext.decodeAudioData(matchFoundSound.slice().buffer);
		audioInitialized = true;
	} catch (error) {
		audioInitialized = false;
		throw error;
	}
}

function playNotificationSound() {
	if (!notificationBuffer || !audioContext || audioContext.state !== "running") return;
	if (currentSource) {
		currentSource.stop();
		currentSource.disconnect();
	}

	const source = audioContext.createBufferSource();
	source.buffer = notificationBuffer;
	source.connect(audioContext.destination);
	source.start(0);
	currentSource = source;
	source.onended = () => {
		if (currentSource === source) currentSource = null;
		source.disconnect();
	};
}

function stopNotificationSound() {
	if (!currentSource) return;
	currentSource.stop();
	currentSource.disconnect();
	currentSource = null;
}

function updateCooldownTimer(seconds) {
	clearTimeout(cooldownTimeout);
	cooldownTimeout = null;
	const endTime = Date.now() + seconds;

	function updateDisplay() {
		const remainingSeconds = Math.ceil((endTime - Date.now()) / 1000);
		if (remainingSeconds <= 0) {
			cooldownTimeout = null;
			queueStatus.textContent = "Ready";
			queueStatus.classList.remove("active");
			statusArea.classList.remove("active");
			queueButton.disabled = false;
			return;
		}

		queueStatus.textContent = `Cooldown: ${formatTime(remainingSeconds)}`;
		queueStatus.classList.remove("active");
		statusArea.classList.remove("active");
		queueButton.disabled = true;
		cooldownTimeout = setTimeout(updateDisplay, 1000);
	}

	updateDisplay();
}

function updateQueueTimer() {
	if (isQueued && queueStartTime) {
		const elapsedTime = Math.floor((Date.now() - queueStartTime) / 1000);
		queueTimerDisplay.textContent = formatTime(elapsedTime);
	}
}

function matchFound(mapId, rawRegion) {
	playNotificationSound();
	matchPopupOverlay.classList.add("active");
	const regionCode = rawRegion.slice(2);
	const regionName = REGION_NAMES[regionCode] ?? regionCode;
	const parsedMapId = Number.parseInt(mapId, 10);
	const foundMapName = Object.entries(MAPS).find(([, data]) => data.number === parsedMapId)?.[0] ?? "unknown";
	foundRegion.textContent = `${regionName}, ${foundMapName}`;

	clearInterval(countdownInterval);
	countdownInterval = null;

	const duration = 60;
	const startTime = Date.now();
	countdownInterval = setInterval(() => {
		const elapsed = Math.floor((Date.now() - startTime) / 1000);
		const remaining = Math.max(0, duration - elapsed);
		countdownTimer.textContent = formatTime(remaining);

		if (remaining <= 0) {
			clearInterval(countdownInterval);
			countdownInterval = null;
			matchPopupOverlay.classList.remove("active");
		}
	}, 1000);

	resetQueueUI();
}

function startQueue() {
	const selectedRegions = Array.from(document.querySelectorAll("#regionCheckboxes input:checked")).map(
		(selector) => selector.value,
	);

	if (selectedRegions.length === 0) {
		queueStatus.textContent = "Select at least one region";
		queueButton.disabled = false;
		isConnecting = false;
		return;
	}

	if (selectedMaps.size === 0) {
		queueStatus.textContent = "Select at least one map";
		queueButton.disabled = false;
		isConnecting = false;
		return;
	}

	const wsUrl = `wss://gamefrontend.svc.krunker.io/v1/matchmaking/queue?token=${info.token}&maps=${Array.from(selectedMaps).join(",")}&regions=${selectedRegions.join(",")}`;

	try {
		queueConnection = new WebSocket(wsUrl);
	} catch (error) {
		console.error("WebSocket creation error:", error);
		queueStatus.textContent = "Connection failed";
		queueButton.disabled = false;
		isConnecting = false;
		return;
	}

	queueConnection.onerror = (error) => {
		console.error("queueConnection error:", error);
		resetQueueUI();
		queueStatus.textContent = "Connection error";
	};

	queueConnection.onopen = () => {
		isQueued = true;
		isConnecting = false;
		queueStartTime = Date.now();
		queueButton.textContent = "Leave Queue";
		queueButton.classList.add("in-queue");
		queueStatus.textContent = "In queue";
		queueStatus.classList.add("active");
		statusArea.classList.add("active");
		updateQueueTimer();
		queueInterval = setInterval(updateQueueTimer, 1000);
		queueButton.disabled = false;
	};

	queueConnection.onmessage = (event) => {
		const data = JSON.parse(event.data);
		switch (data.type) {
			case "QUEUE_STATUS":
				if (data.payload.status === "MATCHED")
					matchFound(data.payload.assignment.extensions.map.trim(), data.payload.assignment.extensions.region);
				break;
			case "ERROR":
				if (data.payload.code === "COOLDOWN") {
					const socket = queueConnection;
					if (socket) {
						socket.onclose = null;
						socket.onerror = null;
						socket.close();
					}
					resetQueueUI();
					updateCooldownTimer(data.payload.payload.cooldown);
				}
				break;
			case "INTERNAL_ERROR":
				queueConnection.close();
				isQueued = false;
				isConnecting = false;
				queueButton.disabled = false;
				break;
		}
	};

	queueConnection.onclose = () => {
		resetQueueUI();
	};
}

function toggleMapSelection(mapNumber) {
	const mapItem = document.querySelector(`.map-item[data-map="${mapNumber}"]`);
	if (selectedMaps.has(mapNumber)) {
		selectedMaps.delete(mapNumber);
		mapItem?.classList.remove("selected");
	} else {
		selectedMaps.add(mapNumber);
		mapItem?.classList.add("selected");
	}

	if (isQueued) queueConnection?.close();
	saveSettings();
}

function initializeMapGrid() {
	mapGrid.innerHTML = "";
	for (const [mapName, data] of Object.entries(MAPS)) {
		const mapItem = document.createElement("div");
		mapItem.className = "map-item";
		mapItem.dataset.map = data.number;

		const img = document.createElement("img");
		img.src = data.url;

		const span = document.createElement("span");
		span.textContent = mapName;

		mapItem.append(img, span);
		mapItem.onclick = () => toggleMapSelection(data.number);
		mapGrid.append(mapItem);
	}
}

loadSettings();

if (info?.region) {
	const regionInput = document.getElementById(info.region);
	if (regionInput) regionInput.checked = true;
}

if (!getLocalStorage()?.getItem("queue_newSelectedMaps")) {
	for (const data of Object.values(MAPS)) {
		selectedMaps.add(data.number);
	}
}

initializeMapGrid();
for (const mapNumber of selectedMaps) {
	document.querySelector(`.map-item[data-map="${mapNumber}"]`)?.classList.add("selected");
}

mapSelectorButton.onclick = () => mapSelectorOverlay.classList.add("active");
closeMapSelectorButton.onclick = () => mapSelectorOverlay.classList.remove("active");
mapSelectorOverlay.onclick = (e) => {
	if (e.target === mapSelectorOverlay) mapSelectorOverlay.classList.remove("active");
};

queueButton.onclick = async () => {
	if (isConnecting) return;

	queueButton.disabled = true;
	isConnecting = true;

	if (isQueued) {
		queueConnection.close();
	} else {
		if (!audioInitialized) await initializeAudio();
		startQueue();
	}
};

closeButton.onclick = () => {
	clearInterval(countdownInterval);
	countdownInterval = null;
	matchPopupOverlay.classList.remove("active");
	stopNotificationSound();
};

for (const selector of regionSelectors.querySelectorAll("input")) {
	selector.onclick = () => {
		if (isQueued) queueConnection?.close();
		saveSettings();
	};
}

window.addEventListener("beforeunload", () => {
	clearInterval(queueInterval);
	clearInterval(countdownInterval);
	clearTimeout(cooldownTimeout);
	stopNotificationSound();
	queueConnection?.close();
	audioContext?.close();
});
