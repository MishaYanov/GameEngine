import {ActionError} from '../editor/components/action-error/action-error';
import {Component, computed, DestroyRef, inject, signal} from '@angular/core';
import {takeUntilDestroyed} from '@angular/core/rxjs-interop';
import {DatePipe} from '@angular/common';
import {getCurrentWindow} from '@tauri-apps/api/window';
import {isTauri} from '@tauri-apps/api/core';
import {getVersion} from '@tauri-apps/api/app';
import {FormControl, FormGroup, ReactiveFormsModule, Validators} from '@angular/forms';
import {ActivatedRoute, Router, RouterLink} from '@angular/router';
import {EditorService} from '../../core/editor/editor.service';
import {type ProjectCreationResult, ProjectService, type ProjectTemplate} from '../../core/project/project.service';
import {ProjectSetupPreview} from './project-setup-preview';
import {RecentProjectsService} from '../../core/project/recent-projects.service';
import {EditorIcon} from '../../shared/icons/editor-icon';
import {EditorMark} from '../../shared/icons/editor-mark';
import {EditorThemePicker} from '../editor-settings/editor-theme-picker';
import {ProjectStart, profiles, type GameProfile} from '../editor/workspace/game-builder/project-start';

@Component({
    selector: 'app-project-setup',
    imports: [ActionError, DatePipe, ReactiveFormsModule, RouterLink, ProjectSetupPreview, EditorIcon, EditorMark, EditorThemePicker],
    templateUrl: './project-setup.html',
    styleUrl: './project-setup.scss',
})
export class ProjectSetup {
    private readonly projects = inject(ProjectService);
    protected readonly recent = inject(RecentProjectsService);
    protected readonly version = signal('');
    private readonly editor = inject(EditorService);
    private readonly start = inject(ProjectStart);
    protected readonly profiles = profiles;
    protected readonly profile = new FormControl<GameProfile | ''>('', {nonNullable:true});
    private readonly router = inject(Router);
    private readonly creating = signal(false);
    private readonly opening = signal(false);
    protected readonly busy = computed(() => this.creating() || this.opening());
    protected readonly choosingDestination = signal(false);
    protected readonly error = signal('');
    protected readonly result = signal<ProjectCreationResult | null>(null);
    protected readonly openMessage = signal('');
    protected readonly desktop = this.projects.nativeAvailable;
    protected readonly openExistingUnavailable = computed(() =>
        !this.desktop || this.busy() || this.choosingDestination(),
    );
    private readonly entry = inject(ActivatedRoute).snapshot.queryParamMap;
    protected readonly demoAvailable = computed(() => this.desktop && this.editor.capabilities()?.demo_project === true);
    protected readonly gameplayAvailable = computed(() => this.desktop &&
        !!this.editor.capabilities()?.gameplay_modules?.some(item => item.id === 'project'));
    protected readonly form = new FormGroup({
        template: new FormControl<ProjectTemplate>('blank', {nonNullable: true}),
        name: new FormControl('', {
            nonNullable: true,
            validators: [
                Validators.required,
                Validators.maxLength(80),
                Validators.pattern(/^[\p{L}\p{N}_ -]+$/u),
            ],
        }),
        destination: new FormControl('', {nonNullable: true, validators: [Validators.required]}),
    });
    protected readonly fromEditor = this.entry.get('from') === 'editor';
    protected readonly page = signal<'recent' | 'new' | 'appearance'>(
        this.fromEditor || !this.recent.projects().length ? 'new' : 'recent',
    );
    protected readonly failedManifest = signal('');
    protected readonly buttonLabel = computed(() =>
        this.creating() ? 'Creating project…' : this.result() ? 'Project created' : 'Create project',
    );
    private readonly prefersDemo = this.entry.get('template') === 'cinder_oath';
    private destroyed = false;

    constructor() {
        inject(DestroyRef).onDestroy(() => this.destroyed = true);
        const {template, name} = this.form.controls;
        template.valueChanges.pipe(takeUntilDestroyed()).subscribe(value => {
            if (name.dirty || this.form.disabled) return;
            if (value === 'crossroads') name.setValue('Crossroads');
            else if (name.value === 'Crossroads') name.setValue('');
        });
        if (!this.desktop) return;
        // A full page navigation can leave the previous editor's custom frame in place.
        if (isTauri() && /Windows/i.test(navigator.userAgent) && getCurrentWindow().label === 'main') {
            void getCurrentWindow().setDecorations(true).catch(() => undefined);
        }
        void getVersion().then(version => this.version.set(version)).catch(() => undefined);
        void this.editor.loadCapabilities().then(() => {
            if (this.destroyed || !this.prefersDemo || !this.demoAvailable() || this.busy() || this.result()) return;
            const {template, name} = this.form.controls;
            if (!template.dirty && !name.dirty) {
                template.setValue('cinder_oath');
                name.setValue('Cinder Oath');
            }
        }).catch(() => undefined);
    }

    protected chooseTemplate(template: ProjectTemplate): void {
        if (this.form.disabled || this.result()) return;
        this.form.controls.template.setValue(template);
        this.form.controls.template.markAsDirty();
    }

    protected show(page: 'recent' | 'new' | 'appearance'): void {
        if (this.busy() || this.choosingDestination()) return;
        this.page.set(page);
        this.error.set('');
        this.openMessage.set('');
        this.failedManifest.set('');
    }

    protected resume(manifest: string): Promise<void> {
        return this.openManifest(manifest, false);
    }

    protected forget(manifest: string): void {
        if (this.openExistingUnavailable()) return;
        this.recent.forget(manifest);
        this.show('recent');
    }

    protected async chooseDestination(): Promise<void> {
        if (!this.desktop || this.busy() || this.choosingDestination() || this.result()) return;
        this.choosingDestination.set(true);
        this.error.set('');
        try {
            const destination = await this.projects.chooseDestination(this.form.controls.destination.value);
            if (destination !== null && !this.destroyed) {
                this.form.controls.destination.setValue(destination);
                this.form.controls.destination.markAsDirty();
            }
        } catch (error: unknown) {
            if (!this.destroyed) this.error.set(this.message(error));
        } finally {
            this.choosingDestination.set(false);
        }
    }

    protected async createProject(): Promise<void> {
        if (this.busy() || this.choosingDestination() || this.result()) return;
        this.form.markAllAsTouched();
        if (this.form.invalid || !this.desktop) return;
        if (this.form.controls.template.value === 'cinder_oath' && !this.demoAvailable()) {
            this.error.set('Cinder Oath is available in the Editor built with the demo project.');
            return;
        }
        this.creating.set(true);
        this.error.set('');
        const template = this.form.controls.template.value;
        this.openMessage.set({
            blank: 'Creating a blank project…',
            gameplay_blank: 'Creating the gameplay module…',
            gameplay_counter: 'Creating the counter module…',
            first_playable: 'Building the Key and Door starter…',
            crossroads: 'Growing the forest, building the village and setting up the quest…',
            cinder_oath: 'Creating an editable copy of Cinder Oath…',
        }[template]);
        this.form.disable();
        try {
            const values = this.form.getRawValue();
            const project = await this.projects.create(values.name, values.destination, values.template);
            if (this.destroyed) return;
            this.result.set(project);
            this.creating.set(false);
            await this.openCreatedProject();
        } catch (error: unknown) {
            if (!this.destroyed) this.error.set(this.message(error));
        } finally {
            this.creating.set(false);
            if (!this.result()) this.form.enable();
            if (!this.result() && !this.destroyed) this.openMessage.set('');
        }
    }

    protected openExistingProject(): Promise<void> {
        return this.openManifest();
    }

    protected async openCreatedProject(): Promise<void> {
        const project = this.result();
        if (project) await this.openManifest(project.manifestPath, true);
    }

    private async openManifest(path?: string, created = false): Promise<void> {
        if (this.destroyed || this.openExistingUnavailable()) return;
        this.failedManifest.set('');
        this.opening.set(true);
        this.form.disable();
        this.error.set('');
        this.openMessage.set(path ? 'Opening your project in the editor…' : 'Choose an existing project.json file…');
        try {
            const pickerGeneration = this.editor.workspaceGeneration();
            const manifest = path ?? await this.editor.chooseProjectManifest();
            if (this.destroyed) return;
            if (manifest === null) {
                this.openMessage.set('');
                return;
            }
            if (pickerGeneration !== this.editor.workspaceGeneration()) {
                throw new Error('The current workspace changed. Choose a project again.');
            }
            // Reloading the launcher can leave a live native workspace behind a fresh Angular session.
            if (!this.editor.snapshot()) await this.editor.restoreWorkspace();
            if (this.destroyed) return;
            // Keep the exact revision reviewed before an asynchronous discard decision.
            const generation = this.editor.workspaceGeneration();
            const reviewed = this.editor.snapshot();
            if (reviewed?.mode === 'play') throw new Error('Stop Play in the editor before opening this project.');
            if (reviewed?.transaction) throw new Error('Finish the current edit in the editor before opening this project.');
            if (this.editor.busy()) throw new Error('Wait for the current editor operation to finish, then open this project.');

            const discardUnsaved = Boolean(reviewed && (
                reviewed.dirty || reviewed.project_dirty || reviewed.scenes.some(scene => scene.dirty)
            ));
            if (discardUnsaved) {
                this.openMessage.set('Waiting for your decision about unsaved changes…');
                const confirmed = await this.editor.confirmProjectDiscard();
                if (this.destroyed) return;
                if (!confirmed) {
                    this.openMessage.set(created ? 'Project created. Your current project remains open.' : 'Opening canceled.');
                    return;
                }
            }
            this.openMessage.set('Opening your project in the editor…');
            await this.editor.openProject(manifest, {
                expectedGeneration: generation,
                expectedRevision: reviewed?.revision ?? null,
                discardUnsaved,
            });
            if (this.destroyed) return;
            const profile = created && this.form.controls.template.value === 'blank' && this.profile.value;
            this.start.pending.set(profile ? {generation:this.editor.workspaceGeneration(), profile} : null);
            if (!await this.router.navigateByUrl('/editor', {replaceUrl: this.desktop})) {
                throw new Error(created
                    ? 'Your project is open. Select Open in Editor to return to it.'
                    : 'Your project is open. Try opening it again to show the Editor.');
            }
        } catch (error: unknown) {
            if (!this.destroyed) {
                this.error.set(this.message(error));
                this.failedManifest.set(created ? '' : path ?? '');
                this.openMessage.set(created ? 'Your project was created and can be opened later.' : '');
            }
        } finally {
            this.opening.set(false);
            if (!this.result() && !this.destroyed) this.form.enable();
        }
    }

    private message(error: unknown): string {
        return error instanceof Error ? error.message : String(error);
    }
}
