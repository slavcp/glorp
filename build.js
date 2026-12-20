const inlineMp3 = {
	name: "inlineMp3",
	setup(build) {
		build.onLoad({ filter: /\.mp3$/ }, async (args) => {
			const bytes = new Uint8Array(await Bun.file(args.path).arrayBuffer());
			return {
				loader: "js",
				contents: `export default Uint8Array.from(atob("${bytes.toBase64()}"), (c) => c.charCodeAt(0));`,
			};
		});
	},
};

const minifyCSS = {
	name: "minifyCSS",
	setup(build) {
		build.onLoad({ filter: /\.css$/ }, async (args) => {
			const result = await Bun.build({
				entrypoints: [args.path],
				minify: true,
			});
			if (!result.success) throw new AggregateError(result.logs, `Failed to minify CSS: ${args.path}`);
			return { loader: "text", contents: await result.outputs[0].text() };
		});
	},
};

const minifyHTML = {
	name: "minifyHTML",
	setup(build) {
		build.onLoad({ filter: /\.html$/ }, async (args) => {
			const contents = await Bun.file(args.path).text();
			return { loader: "text", contents: contents.replace(/\s+/g, " ").trim() };
		});
	},
};

const bundleQueueScript = {
	name: "bundleQueueScript",
	setup(build) {
		build.onLoad({ filter: /[/\\]queue\.js$/ }, async (args) => {
			const result = await Bun.build({
				entrypoints: [args.path],
				minify: true,
				format: "iife",
				target: "browser",
				plugins: [inlineMp3],
			});
			if (!result.success) throw new AggregateError(result.logs, `Failed to bundle queue script: ${args.path}`);
			return { loader: "text", contents: await result.outputs[0].text() };
		});
	},
};

console.log("Starting Bun build process...");
const result = await Bun.build({
	entrypoints: ["./src/frontend/main.js"],
	minify: true,
	format: "esm",
	target: "browser",
	outdir: "./target",
	naming: "bundle.js",
	plugins: [minifyHTML, minifyCSS, bundleQueueScript, inlineMp3],
});

if (!result.success) {
	console.error("Build failed:");
	for (const log of result.logs) console.error(log);
	process.exit(1);
}

console.log("Build completed successfully!");
