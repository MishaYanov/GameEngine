import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import {vi} from 'vitest';
import {type BiomeRule, readBiomePreview, readBiomeRule, validBiomeProvenance} from '../../../../core/editor/biome.models';
import {EditorService} from '../../../../core/editor/editor.service';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import {SceneEditingService} from '../scene-editing.service';
import {BiomeTools} from './biome-tools';

const ruleId = '11111111-1111-4111-8111-111111111111';
const model = '22222222-2222-4222-8222-222222222222';
const mesh = '33333333-3333-4333-8333-333333333333';
const revision = '44444444-4444-4444-8444-444444444444';
const drainage = '55555555-5555-4555-8555-555555555555';
const draftId = '66666666-6666-4666-8666-666666666666';
const scope = {workspaceGeneration: 2, nativeGeneration: 18, revision: 9};
const guard = {expected_generation: scope.nativeGeneration, expected_revision: scope.revision};

const savedRule: BiomeRule = {schema_version: 1, rule_id: ruleId, seed: 8, density_per_square_metre: 0.2,
    minimum_spacing_metres: 1, palette: [{model, mesh, weight: 3}], scale_range: [1, 2], yaw_range_degrees: [0, 360],
    surface_layers: 1, elevation: [-20, 100], slope_degrees: [0, 45], moisture: [0.2, 0.8]};

describe('biome rule and regeneration tools', () => {
    async function setup() {
        const snapshot = {active_scene_id: 'main', revision: 9, mode: 'edit', project: {world_regions: [
            {world: 'main', scene: 'east'}, {world: 'main', scene: 'west'}, {world: 'other', scene: 'ignored'},
        ]}};
        const generated = {key: 'plant', name: 'Alder', biome_provenance: {rule_id: ruleId, candidate: 42}};
        const preview = {draft_id: draftId, placements: 3, removals: 1, rejected: 9, cells: ['east', 'west']};
        const editor = {
            nativeAvailable: true, workspaceGeneration: signal(2), snapshot: signal(snapshot),
            document: signal({entities: [generated]}), selection: signal<string[]>([]),
            capabilities: signal({biome_authoring: true}),
            catalogueFiles: signal([
                {asset_id: revision, kind: 'biome_rule', path: 'biomes/meadow.biome.json'},
                {asset_id: drainage, kind: 'terrain_drainage', path: 'terrain/field.drainage'},
            ]),
            modelAssets: signal([{name: 'Plant', asset_id: model, kind: 'model', meshes: [{id: mesh, name: 'Alder'}]}]),
            assets: vi.fn().mockResolvedValue([]), authoringScope: vi.fn().mockResolvedValue(scope),
            loadBiomeRule: vi.fn().mockResolvedValue(savedRule), previewBiome: vi.fn().mockResolvedValue(preview),
            publishBiomeRule: vi.fn(({rule}: {rule: BiomeRule}) => Promise.resolve({asset_id: revision, rule_id: rule.rule_id})),
            commitBiome: vi.fn().mockResolvedValue(snapshot), cancelBiome: vi.fn().mockResolvedValue(undefined),
            keepBiomeFoliage: vi.fn().mockResolvedValue(snapshot),
        };
        TestBed.configureTestingModule({providers: [
            {provide: EditorService, useValue: editor},
            {provide: ViewportEditorService, useValue: {authoringGesture: signal(false), pending: signal(0)}},
            {provide: SceneEditingService, useValue: {ready: signal(true), error: signal(null),
                withCommittedEdit: async (action: () => Promise<void>) => { await action(); return true; }}},
        ]});
        const fixture = TestBed.createComponent(BiomeTools);
        const host: HTMLElement = fixture.nativeElement;
        const button = (name: string) => [...host.querySelectorAll('button')].find(item => item.textContent.trim() === name);
        const field = (label: string) => host.querySelector<HTMLInputElement>(`input[aria-label="${label}"]`) ??
            [...host.querySelectorAll('label')].find(item => item.firstChild?.textContent?.trim() === label)
                ?.querySelector<HTMLInputElement | HTMLSelectElement>('input, select');
        const edit = async (label: string, value: string) => {
            const control = field(label);
            if (!control) throw new Error(`Missing ${label}`);
            control.value = value;
            control.dispatchEvent(new Event('input', {bubbles: true}));
            control.dispatchEvent(new Event('change', {bubbles: true}));
            await fixture.whenStable();
        };
        await fixture.whenStable();
        button('Biomes')?.click();
        await fixture.whenStable();
        return {fixture, host, editor, button, field, edit};
    }

    it('saves a seeded palette under a stable identity across revisions and previews bounded scene area', async () => {
        const panel = await setup();
        expect(panel.button('Save Rule Revision')?.disabled).toBe(true);
        panel.button('Add Palette Mesh')?.click();
        await panel.fixture.whenStable();
        panel.button('Save Rule Revision')?.click();
        await panel.fixture.whenStable();
        const first = panel.editor.publishBiomeRule.mock.calls[0][0].rule;
        expect(first.palette).toEqual([{model, mesh, weight: 1}]);
        expect(first.rule_id).toMatch(/^[0-9a-f-]{36}$/);
        await panel.edit('Seed', '17');
        panel.button('Save Rule Revision')?.click();
        await panel.fixture.whenStable();
        expect(panel.editor.publishBiomeRule.mock.calls[1][0].rule).toMatchObject({rule_id: first.rule_id, seed: 17});

        panel.button('Preview Regeneration')?.click();
        await panel.fixture.whenStable();
        expect(panel.editor.previewBiome).toHaveBeenCalledWith({...guard, draft: {world: 'main', cell_ids: [],
            bounds: {min: [0, -10, 0], max: [10, 10, 10]}, rule_revision: revision, drainage: null}}, 2);
        expect(panel.host.querySelector('[role="status"]')?.textContent).toContain('3 placements');
        panel.button('Commit Regeneration')?.click();
        await panel.fixture.whenStable();
        expect(panel.editor.commitBiome).toHaveBeenCalledExactlyOnceWith({...guard, scene_id: 'main', draft_id: draftId}, 2);
    });

    it('requires drainage for a saved moisture rule and commits only current native reviews', async () => {
        const panel = await setup();
        await panel.edit('Rule revision', revision);
        expect(panel.editor.loadBiomeRule).toHaveBeenCalledWith('main', revision, scope);
        expect(panel.field('Seed')?.value).toBe('8');
        expect(panel.button('Preview Regeneration')?.disabled).toBe(true);
        await panel.edit('Target', 'cells');
        for (const name of ['east', 'west']) {
            [...panel.host.querySelectorAll('label')].find(item => item.textContent.trim() === name)
                ?.querySelector('input')?.click();
        }
        await panel.edit('Drainage field', drainage);
        panel.button('Preview Regeneration')?.click();
        await panel.fixture.whenStable();
        expect(panel.editor.previewBiome).toHaveBeenCalledWith({...guard, draft: {world: 'main', cell_ids: ['east', 'west'],
            bounds: null, rule_revision: revision, drainage}}, 2);
        panel.button('Cancel Preview')?.click();
        await panel.fixture.whenStable();
        expect(panel.editor.cancelBiome).toHaveBeenCalledWith({...guard, scene_id: 'main', draft_id: draftId}, 2);
        [...panel.host.querySelectorAll('label')].find(item => item.textContent.trim() === 'Replace saved exclusion areas')
            ?.querySelector('input')?.click();
        await panel.fixture.whenStable();
        panel.button('Add Exclusion Area')?.click();
        await panel.fixture.whenStable();
        await panel.edit('Exclusion 1 maximum X', '0');
        expect(panel.button('Preview Regeneration')?.disabled).toBe(true);
        await panel.edit('Exclusion 1 maximum X', '2');
        panel.button('Preview Regeneration')?.click();
        await panel.fixture.whenStable();
        expect(panel.editor.previewBiome).toHaveBeenNthCalledWith(2, {...guard, draft: {world: 'main', cell_ids: ['east', 'west'],
            bounds: null, rule_revision: revision, drainage, exclusion_areas: [{min_xz: [0, 0], max_xz: [2, 1]}]}}, 2);
        panel.button('Cancel Preview')?.click();
        await panel.fixture.whenStable();
        panel.host.querySelector<HTMLButtonElement>('button[aria-label="Remove exclusion 1"]')?.click();
        await panel.fixture.whenStable();
        panel.button('Preview Regeneration')?.click();
        await panel.fixture.whenStable();
        expect(panel.editor.previewBiome).toHaveBeenNthCalledWith(3, {...guard, draft: {world: 'main', cell_ids: ['east', 'west'],
            bounds: null, rule_revision: revision, drainage, exclusion_areas: []}}, 2);
        panel.editor.snapshot.update(current => ({...current, revision: 10}));
        await panel.fixture.whenStable();
        expect(panel.button('Commit Regeneration')).toBeUndefined();
    });

    it('preserves an ordinary selected generated object through Keep as Manual', async () => {
        const panel = await setup();
        expect(panel.button('Keep as Manual')).toBeUndefined();
        panel.editor.selection.set(['plant']);
        await panel.fixture.whenStable();
        panel.button('Keep as Manual')?.click();
        await panel.fixture.whenStable();
        expect(panel.editor.keepBiomeFoliage).toHaveBeenCalledWith({...guard, scene_id: 'main', key: 'plant'}, 2);
    });

    it('rejects duplicate palette identities, out-of-range provenance, and repeated review cells', () => {
        expect(readBiomeRule(savedRule)).toEqual(savedRule);
        expect(() => readBiomeRule({...savedRule, palette: [...savedRule.palette, ...savedRule.palette]})).toThrow();
        expect(validBiomeProvenance({rule_id: ruleId, candidate: 8000})).toBe(false);
        expect(() => readBiomePreview({draft_id: draftId, placements: 3, removals: 0, rejected: 9, cells: ['east', 'east']})).toThrow();
    });
});
