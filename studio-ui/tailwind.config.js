/** @type {import('tailwindcss').Config} */
export default {
  content: ["./index.html", "./src/**/*.{ts,tsx}"],
  theme: {
    extend: {
      fontFamily: {
        display: ['"Newsreader"', '"Iowan Old Style"', "Palatino", "Georgia", "serif"],
        sans: ['"Figtree"', '"Avenir Next"', '"Segoe UI"', "sans-serif"],
        mono: ['"IBM Plex Mono"', "ui-monospace", "SFMono-Regular", "monospace"],
      },
      colors: {
        obsidian: "#0c0e11",
        graphite: "#14171c",
        panel: "#1b1f26",
        raised: "#232830",
        well: "#101318",
        rule: "#313842",
        ruleStrong: "#4a5562",
        paper: "#f3efe6",
        mist: "#a7ada6",
        faint: "#6e766f",
        brass: "#c6a36a",
        brassDeep: "#8c6d3c",
        ink: "#16130e",
        sage: "#8faf9c",
        clay: "#d7a08c",
      },
      boxShadow: {
        drawer: "0 18px 50px rgba(0, 0, 0, 0.38)",
      },
    },
  },
  plugins: [],
};
