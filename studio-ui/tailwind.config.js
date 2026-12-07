/** @type {import('tailwindcss').Config} */
export default {
  content: ["./index.html", "./src/**/*.{ts,tsx}"],
  theme: {
    extend: {
      fontFamily: {
        sans: [
          "-apple-system",
          "BlinkMacSystemFont",
          '"Segoe UI"',
          "Roboto",
          "Inter",
          '"Helvetica Neue"',
          "sans-serif",
        ],
        mono: ["ui-monospace", "SFMono-Regular", "Menlo", "Consolas", "monospace"],
      },
      colors: {
        obsidian: "#202020",
        graphite: "#161616",
        panel: "#1a1a1a",
        raised: "#2a2a2a",
        well: "#141414",
        rule: "#333333",
        ruleStrong: "#4a4a4a",
        paper: "#dcddde",
        mist: "#999999",
        faint: "#666666",
        brass: "#7f6df2",
        brassDeep: "#8879ff",
        ink: "#ffffff",
        sage: "#44cf6e",
        clay: "#fb464c",
      },
    },
  },
  plugins: [],
};
