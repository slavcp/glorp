const externalQueue = document.createElement("button");

externalQueue.textContent = "open_in_new";
externalQueue.style = `background-color: #5ce05a;
    color: #ffffff;
    border-radius: 9px;
    padding: 20px 21px;
    font-family: 'Material Icons Outlined';
    cursor: pointer;
    font-size: 20px;
    text-shadow: 2px 2px 0px black !important;
	margin-left: 2px;`;

externalQueue.onclick = openExtQueue;

hook(window, "openRankedMenu", function (args, original) {
	const result = original.apply(this, args);
	const footer = document.querySelector(".footer-controls");
	if (footer) footer.insertBefore(externalQueue, footer.lastElementChild);
	return result;
});

function openExtQueue() {
	const screenWidth = window.screen.width;
	const screenHeight = window.screen.height;
	const windowWidth = 850;
	const windowHeight = 350;
	const left = (screenWidth - windowWidth) / 2;
	const top = (screenHeight - windowHeight) / 2;
	const queueWindow = window.open(
		"about:blank",
		"_blank",
		`width=${windowWidth},height=${windowHeight},left=${left},top=${top}`,
	);
	if (!queueWindow) return;

	let region = document.querySelector(".region-indicator")?.textContent.split(": ")[1] ?? "";
	switch (region) {
		case "North America":
			region = "na";
			break;
		case "Europe":
			region = "eu";
			break;
		case "Asia":
			region = "as";
			break;
	}
	const rawToken = localStorage.getItem("__FRVR_auth_access_token") ?? "";
	const token = rawToken.replaceAll('"', "").replace("/", "");
	const allRegions = localStorage.getItem("s_rankedAllRegions") === "true";
	queueWindow.info = {
		allRegions,
		token,
		region,
	};

	import("../components/queue/index.html").then((html) => {
		const parser = new DOMParser();
		const doc = parser.parseFromString(html.default, "text/html");
		for (const child of doc.body.children) queueWindow.document.body.appendChild(child.cloneNode(true));

		for (const child of doc.head.children) {
			if (child.tagName === "SCRIPT") {
				const script = document.createElement("script");
				script.textContent = child.textContent;
				queueWindow.document.head.appendChild(script);
			} else queueWindow.document.head.appendChild(child.cloneNode(true));
		}
	});
}
