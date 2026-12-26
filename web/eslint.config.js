import tseslint from "typescript-eslint";
import hooks from "eslint-plugin-react-hooks";

const letters = /\p{L}{2,}/u;
const ATTRIBUTES = new Set(["aria-label", "title", "placeholder", "alt", "label", "sub", "lost", "submitLabel", "cancelLabel"]);

/** Every visible text goes through t(). */
const literalText = {
  create(context) {
    // Names and keys that are the same in every language.
    const same = (value) => /^\s*(Time Will Bill|Ctrl\+\w)\s*$/.test(value);
    const report = (node) => context.report({ node, message: 'Visible text must go through t("…").' });
    return {
      JSXText(node) {
        if (letters.test(node.value) && !same(node.value)) report(node);
      },
      JSXExpressionContainer(node) {
        const value = node.expression;
        if (value.type === "Literal" && typeof value.value === "string" && letters.test(value.value) && node.parent.type !== "JSXAttribute") report(node);
      },
      JSXAttribute(node) {
        let value = node.value;
        if (value?.type === "JSXExpressionContainer") value = value.expression;
        if (ATTRIBUTES.has(node.name.name) && value?.type === "Literal" && typeof value.value === "string" && letters.test(value.value)) report(node);
      },
    };
  },
};

export default tseslint.config(
  { ignores: ["dist/**", "dist-walk/**"] },
  ...tseslint.configs.recommended,
  {
    files: ["src/**/*.{ts,tsx}", "mock/**/*.ts"],
    plugins: { "react-hooks": hooks, twb: { rules: { "no-literal-text": literalText } } },
    rules: {
      "react-hooks/rules-of-hooks": "error",
      "react-hooks/exhaustive-deps": "error",
      "@typescript-eslint/no-explicit-any": "error",
      "@typescript-eslint/no-unused-vars": ["error", { varsIgnorePattern: "^_", argsIgnorePattern: "^_" }],
      "twb/no-literal-text": "error",
    },
  },
  // The page that shows the kit is for developers; its sample words are not part of the program.
  { files: ["src/app/pages/KitPage.tsx", "src/**/*.test.tsx"], rules: { "twb/no-literal-text": "off" } },
);
