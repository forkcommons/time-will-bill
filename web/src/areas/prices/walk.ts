// For `npm run walk` against a running program: a client and a project behind the sample addresses.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  // Both doors belong to other areas; where they are not built yet, the sample pages say "not found".
  for (const [path, body] of [["/api/v1/clients", { name: "Walk client" }], ["/api/v1/projects", { name: "Walk project", client_id: 1 }]] as const) {
    const reply = await post(path, body);
    if (![201, 404, 409, 501].includes(reply.status())) throw new Error(`prices: seeding ${path} failed with ${reply.status()}`);
  }
}
