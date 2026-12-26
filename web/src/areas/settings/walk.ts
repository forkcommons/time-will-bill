// For `npm run walk` against a running program: the email template behind the sample addresses.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const reply = await post("/api/v1/email-templates", {
    name: "Walk Template",
    description: "Made by the walk.",
    html: "<p>Hello {{ invoice.client_name }}</p>",
    css: "p { color: #1b4d89; }",
    is_default: false,
  });
  // 400: a template with this name is already there.
  if (![201, 400].includes(reply.status())) throw new Error(`settings: seeding failed with ${reply.status()}`);
}
