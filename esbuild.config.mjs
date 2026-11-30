import { readFile } from "node:fs/promises";
import { build, transform } from "esbuild";

export const minifyCSS = {
	name: "minifyCSS",
	setup(build) {
		build.onLoad({ filter: /\.css$/ }, async (args) => {
			const file = await readFile(args.path, "utf8");
			const css = await transform(file, { loader: "css", minify: true });
			return { loader: "text", contents: css.code };
		});
	},
};

export const minifyHTML = {
	name: "minifyHTML",
	setup(build) {
		build.onLoad({ filter: /\.html$/ }, async (args) => {
			const contents = await readFile(args.path, "utf8");
			return { loader: "text", contents: contents.replace(/\s+/g, " ").trim() };
		});
	},
};

console.log("Starting esbuild process...");
await build({
	entryPoints: ["./src/frontend/main.js"],
	bundle: true,
	minify: true,
	format: "esm",
	treeShaking: true,
	minifyWhitespace: true,
	minifySyntax: true,
	ignoreAnnotations: true,
	loader: {
		".html": "text",
		".mp3": "binary",
	},
	outfile: "./target/bundle.js",
	plugins: [minifyHTML, minifyCSS],
})
	.then(() => {
		console.log("Build completed successfully!");
	})
	.catch((error) => {
		console.error("Build failed:", error);
		process.exit(1);
	});
