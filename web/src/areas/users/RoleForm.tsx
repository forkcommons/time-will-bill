import { useEffect, useState, type FormEvent } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import { api, Button, Card, Data, ErrorBox, Loading, PageHead, Stack, t, useToast } from "../../kit";
import { groupPermissions, rolesApi } from "./parts.tsx";
import type { ModuleOption, PermissionRow, RoleDetailView, RoleRow } from "./types/index.ts";

export default function RoleForm() {
  const { id } = useParams();
  const editing = Boolean(id);
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const permissions = useQuery({ queryKey: ["permissions"], queryFn: () => api.get<{ items: PermissionRow[] }>("/api/v1/permissions") });
  const modules = useQuery({ queryKey: ["modules", "options"], queryFn: () => api.get<{ items: ModuleOption[] }>("/api/v1/modules/options") });
  const role = useQuery({
    queryKey: ["role", id],
    queryFn: () => api.get<RoleDetailView>(`${rolesApi}/${id}`),
    enabled: editing,
  });
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [chosen, setChosen] = useState<number[]>([]);
  const [hidden, setHidden] = useState<string[]>([]);
  const [loaded, setLoaded] = useState(!editing);
  const [error, setError] = useState<unknown>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (!role.data || loaded) return;
    setName(role.data.name);
    setDescription(role.data.description ?? "");
    setChosen(role.data.permissions.map((p) => p.id));
    setHidden(role.data.hidden_module_ids);
    setLoaded(true);
  }, [role.data, loaded]);

  const toggle = <T,>(list: T[], value: T) => (list.includes(value) ? list.filter((x) => x !== value) : [...list, value]);
  const toggleAll = <T,>(list: T[], values: T[]) => (values.every((v) => list.includes(v)) ? list.filter((x) => !values.includes(x)) : [...new Set([...list, ...values])]);
  const isSystem = editing && Boolean(role.data?.is_system_role);

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (busy) return;
    setBusy(true);
    setError(null);
    const body = { name, description, permissions: chosen, hidden_modules: hidden };
    try {
      if (editing) {
        await api.put(`${rolesApi}/${id}`, body);
        toast(t("Role updated successfully"));
      } else {
        const made = await api.post<{ role: RoleRow }>(rolesApi, body);
        toast(t("Role created successfully"));
        await client.invalidateQueries({ queryKey: ["roles"] });
        await navigate(`/admin/roles/${made.role.id}`);
        return;
      }
      await Promise.all([client.invalidateQueries({ queryKey: ["roles"] }), client.invalidateQueries({ queryKey: ["role", id] })]);
      await navigate(`/admin/roles/${id}`);
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };

  if (editing && (role.isPending || !loaded)) {
    if (role.error) return <ErrorBox error={role.error} retry={() => void role.refetch()} />;
    return <Loading />;
  }
  const permGroups = groupPermissions(permissions.data?.items ?? []);
  const moduleGroups = new Map<string, ModuleOption[]>();
  for (const item of modules.data?.items ?? []) {
    const list = moduleGroups.get(item.category) ?? [];
    list.push(item);
    moduleGroups.set(item.category, list);
  }
  return (
    <form className="form" onSubmit={(e) => void submit(e)} noValidate>
      <Stack gap="large">
        <PageHead
          title={editing ? t("Edit Role") : t("Create New Role")}
          sub={editing ? <Data>{role.data?.name ?? ""}</Data> : t("Give the role a name and choose its permissions")}
          back={{ to: editing ? `/admin/roles/${id}` : "/admin/roles", label: t("Back to Roles") }}
        />
        <ErrorBox error={error} />
        <Card>
          <Stack>
            <div className="field">
              <label htmlFor="role-name">{t("Role Name")}</label>
              <input id="role-name" name="name" type="text" value={name} required readOnly={isSystem} autoComplete="off" onChange={(e) => setName(e.target.value)} />
              <p className="help">{isSystem ? t("System role names cannot be changed") : t("A unique name for this role")}</p>
            </div>
            <div className="field">
              <label htmlFor="role-description">{t("Description")}</label>
              <textarea id="role-description" name="description" rows={3} value={description} onChange={(e) => setDescription(e.target.value)} />
              <p className="help">{t("Optional description of this role")}</p>
            </div>
          </Stack>
        </Card>
        {permissions.isPending && <Loading />}
        {!permissions.isPending && (
          <Card title={t("Permissions")}>
            <p className="muted">{t("Select the permissions this role should have:")}</p>
            <Stack gap="large">
              {permGroups.map(([category, perms]) => {
                const ids = perms.map((p) => p.id);
                return (
                  <section key={category} className="stack">
                    <div className="row between">
                      <h3><Data>{category.replaceAll("_", " ")}</Data></h3>
                      <Button small onClick={() => setChosen(toggleAll(chosen, ids))}>{t("Toggle All")}</Button>
                    </div>
                    <div className="checks">
                      {perms.map((p) => (
                        <label key={p.id} className="check">
                          <input type="checkbox" checked={chosen.includes(p.id)} onChange={() => setChosen(toggle(chosen, p.id))} />
                          <span className="stack">
                            <Data>{p.name.replaceAll("_", " ")}</Data>
                            {p.description && <span className="muted"><Data>{p.description}</Data></span>}
                          </span>
                        </label>
                      ))}
                    </div>
                  </section>
                );
              })}
            </Stack>
          </Card>
        )}
        {modules.data && moduleGroups.size > 0 && (
          <Card title={t("Module visibility")}>
            <p className="muted">{t("Select which modules should be hidden for this role. Hidden modules will not appear in the navigation and cannot be accessed directly.")}</p>
            <Stack gap="large">
              {[...moduleGroups.entries()].map(([category, list]) => {
                const ids = list.map((m) => m.id);
                return (
                  <section key={category} className="stack">
                    <div className="row between">
                      <h3><Data>{category.replaceAll("_", " ")}</Data></h3>
                      <Button small onClick={() => setHidden(toggleAll(hidden, ids))}>{t("Toggle All")}</Button>
                    </div>
                    <div className="checks">
                      {list.map((m) => (
                        <label key={m.id} className="check">
                          <input type="checkbox" checked={hidden.includes(m.id)} onChange={() => setHidden(toggle(hidden, m.id))} />
                          <span className="stack">
                            <span>{t("Hide")} <Data>{m.name}</Data></span>
                            {m.description && <span className="muted"><Data>{m.description}</Data></span>}
                          </span>
                        </label>
                      ))}
                    </div>
                  </section>
                );
              })}
            </Stack>
          </Card>
        )}
        <div className="row end form-actions">
          <Button onClick={() => void navigate(editing ? `/admin/roles/${id}` : "/admin/roles")}>{t("Cancel")}</Button>
          <Button type="submit" variant="primary" disabled={busy}>{editing ? t("Update Role") : t("Create Role")}</Button>
        </div>
      </Stack>
    </form>
  );
}
