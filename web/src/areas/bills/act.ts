import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useToast } from "../../kit";

/** Runs one change of a bill, shows what the program says about it and loads the bill again.
 *  A change that resolves to `false` was taken another way (a question was asked): no success toast. */
export function useAct() {
  const client = useQueryClient();
  const toast = useToast();
  const [error, setError] = useState<unknown>(null);
  const run = async (change: () => Promise<unknown>, done?: string) => {
    setError(null);
    try {
      const reply = (await change()) as { warnings?: string[]; warning?: string | null } | false | undefined;
      if (reply !== false) {
        for (const warning of [...(reply?.warnings ?? []), ...(reply?.warning ? [reply.warning] : [])]) toast(warning);
        if (done) toast(done);
      }
    } catch (e) {
      setError(e);
    }
    await client.invalidateQueries({ queryKey: ["invoices"] });
  };
  return { run, error };
}
