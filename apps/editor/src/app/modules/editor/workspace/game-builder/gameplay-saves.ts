interface Rename {version: string; typed: boolean; before: string; after: string}
interface Upgrade {from_version: number; rename_values: Record<string, string>; rename_variables: Record<string, string>}

const dictionary = (value: unknown): value is Record<string, unknown> =>
    !!value && typeof value === 'object' && !Array.isArray(value);

export function readSave({save_id = '', save_version, save_migrations = []}: Record<string, unknown>) {
    if (typeof save_id !== 'string' || (save_version !== undefined && typeof save_version !== 'number')
        || !Array.isArray(save_migrations)) return null;
    const renames: Rename[] = [];
    const versions = new Set<number>();
    for (const migration of save_migrations) {
        if (!dictionary(migration) || typeof migration['from_version'] !== 'number'
            || versions.has(migration['from_version']) || Object.keys(migration).some(key =>
                !['from_version', 'rename_values', 'rename_variables'].includes(key))) return null;
        versions.add(migration['from_version']);
        const count = renames.length;
        for (const key of ['rename_values', 'rename_variables']) {
            const map = migration[key];
            if (map === undefined) continue;
            if (!dictionary(map)) return null;
            for (const [before, after] of Object.entries(map)) {
                if (typeof after !== 'string') return null;
                renames.push({version: String(migration['from_version']), typed: key === 'rename_variables', before, after});
            }
        }
        if (renames.length === count) return null;
    }
    return {id: save_id, version: String(save_version ?? ''), renames};
}

type Save = NonNullable<ReturnType<typeof readSave>>;
const validVersion = (value: string) => /^[1-9]\d*$/.test(value) && Number(value) <= 4294967295;
const validId = (value: string) => /^[A-Za-z0-9_.-]{1,64}$/.test(value);

export function saveProblem(save: Save, variables: {name: string; persistent: boolean}[], runtime: Set<string>) {
    if (!save.id && !save.version && !save.renames.length) return '';
    if (!validId(save.id) || !validVersion(save.version)) return 'Enter a save ID and a positive 32-bit save version.';
    const versions = new Set(save.renames.map(row => row.version));
    if (versions.size > 16) return 'Upgrade up to 16 earlier versions.';
    for (const version of versions) {
        if (!validVersion(version) || +version >= +save.version) return 'Choose an earlier save version for each upgrade.';
        const rows = save.renames.filter(row => row.version === version);
        const typed = rows.filter(row => row.typed).length;
        if (typed > 32 || rows.length - typed > 128) return 'Rename up to 32 variables and 128 integers per version.';
        const keys = new Set<string>();
        for (const {before, after, typed} of rows) {
            for (const key of [before, after]) {
                if (!validId(key) || keys.has(key)) return 'Use distinct old and new keys within each version.';
                keys.add(key);
            }
            const variable = variables.find(item => item.name === after);
            if (runtime.has(after) || (typed ? !variable?.persistent : !!variable)) {
                return 'Keep each key in its original namespace and choose a persistent destination.';
            }
        }
    }
    return '';
}

export function writeSave(next: Record<string, unknown>, save: Save) {
    delete next['save_migrations'];
    if (!save.id) {
        delete next['save_id'];
        delete next['save_version'];
        return;
    }
    next['save_id'] = save.id;
    next['save_version'] = Number(save.version);
    const upgrades = new Map<string, Upgrade>();
    for (const row of save.renames) {
        const upgrade = upgrades.get(row.version) ?? {
            from_version: Number(row.version), rename_values: Object.create(null), rename_variables: Object.create(null),
        };
        upgrade[row.typed ? 'rename_variables' : 'rename_values'][row.before] = row.after;
        upgrades.set(row.version, upgrade);
    }
    if (upgrades.size) next['save_migrations'] = [...upgrades.values()];
}
