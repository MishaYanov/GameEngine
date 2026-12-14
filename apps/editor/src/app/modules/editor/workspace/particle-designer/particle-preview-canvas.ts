import {
    afterRenderEffect,
    Component,
    DestroyRef,
    DOCUMENT,
    effect,
    ElementRef,
    inject,
    input,
    signal,
    viewChild
} from '@angular/core';
import type {ParticleEmitterSettings} from '../../../../core/editor/editor.models';
import {particleAppearanceAt} from '../../../../core/editor/particle-emitter.models';
import {ParticlePreview} from './particle-preview';

const SPRITE_TINT_VARIANTS = 16;
const CURVED_SPRITE_PREVIEW_SIZE = 256;

@Component({
    selector: 'editor-particle-preview',
    template: `
        <canvas #canvas role="img" aria-label="Animated particle preview"></canvas>
        @if (decodeError()) { <p role="status">{{ decodeError() }}</p> }
    `,
    styles: `
        :host, canvas {
            display: block;
            inline-size: 100%;
        }
        canvas {
            block-size: var(--particle-preview-height, min(28rem, 48dvh));
            min-block-size: 12rem;
            border: var(--border-width) solid var(--color-border);
            border-radius: .5rem;
            background: radial-gradient(ellipse at center, #21314a, #101724);
        }
    `,
})
export class ParticlePreviewCanvas {
    readonly settings = input<ParticleEmitterSettings | null>(null);
    readonly sprite = input<Blob | null>(null);
    readonly running = input(true);
    readonly restart = input(0);
    private readonly canvas = viewChild.required<ElementRef<HTMLCanvasElement>>('canvas');
    private readonly document = inject(DOCUMENT);
    private readonly window = this.document.defaultView;
    private readonly spriteBitmap = signal<ImageBitmap | null>(null);
    protected readonly decodeError = signal<string | null>(null);
    private spritePreview: HTMLCanvasElement | null = null;
    private spriteVariants = 1;
    private spriteTint = '';
    private preparedBitmap: ImageBitmap | null = null;
    private context: CanvasRenderingContext2D | null = null;
    private preview: ParticlePreview | null = null;
    private configuration: ParticleEmitterSettings | null = null;
    private restartToken = 0;
    private resizeObserver: ResizeObserver | null = null;
    private observing = false;
    private frame = 0;
    private previousTime: number | null = null;

    constructor() {
        effect(onCleanup => {
            const sprite = this.sprite();
            this.spriteBitmap.set(null);
            this.decodeError.set(null);
            if (!sprite) return;
            if (typeof createImageBitmap !== 'function') {
                this.decodeError.set('This preview cannot decode sprites. Use Game Preview to view this emitter.');
                return;
            }
            let current = true;
            let bitmap: ImageBitmap | null = null;
            onCleanup(() => {
                current = false;
                bitmap?.close();
            });
            void createImageBitmap(sprite).then(decoded => {
                if (current) {
                    bitmap = decoded;
                    this.spriteBitmap.set(decoded);
                } else decoded.close();
            }, () => {
                if (current) this.decodeError.set('This PNG could not be decoded for the preview.');
            });
        });
        afterRenderEffect(() => {
            const canvas = this.canvas().nativeElement;
            const settings = this.settings();
            const restart = this.restart();
            const running = this.running();
            const bitmap = this.spriteBitmap();
            this.stop();
            if (!this.window) return;
            if (!this.observing) {
                this.context = canvas.getContext('2d');
                if (!this.context) return;
                this.observing = true;
                if (typeof ResizeObserver !== 'undefined') {
                    this.resizeObserver = new ResizeObserver(this.resize);
                    this.resizeObserver.observe(canvas);
                } else this.window.addEventListener('resize', this.resize);
            }
            if (settings !== this.configuration || restart !== this.restartToken) {
                this.configuration = settings;
                this.restartToken = restart;
                this.preview = settings ? new ParticlePreview(settings) : null;
            }
            this.prepareSprite(bitmap, settings);
            this.resize();
            if (running && this.preview && this.preview.settings.rate_per_second > 0) {
                this.frame = this.window.requestAnimationFrame(this.animate);
            }
        });
        inject(DestroyRef).onDestroy(() => {
            this.stop();
            this.resizeObserver?.disconnect();
            this.window?.removeEventListener('resize', this.resize);
        });
    }

    private prepareSprite(bitmap: ImageBitmap | null, settings: ParticleEmitterSettings | null): void {
        const variants = settings?.lifetime_curve ? SPRITE_TINT_VARIANTS : 1;
        const colors = Array.from({length: variants}, (_, index) => settings && variants > 1
            ? particleAppearanceAt(settings, index / (variants - 1)).color : settings?.color ?? [1, 1, 1]);
        const alpha = settings?.sprite_blend === 'alpha';
        const tint = `${alpha}:${colors.join(',')}`;
        if (bitmap === this.preparedBitmap && tint === this.spriteTint) return;
        this.preparedBitmap = bitmap;
        this.spriteTint = tint;
        this.spriteVariants = variants;
        if (!bitmap) {
            this.spritePreview = null;
            return;
        }
        const canvas = this.spritePreview ?? this.document.createElement('canvas');
        const scale = variants > 1 ? Math.min(1, CURVED_SPRITE_PREVIEW_SIZE / Math.max(bitmap.width, bitmap.height)) : 1;
        const width = Math.max(1, Math.round(bitmap.width * scale));
        const height = Math.max(1, Math.round(bitmap.height * scale));
        canvas.width = width * variants;
        canvas.height = height;
        const context = canvas.getContext('2d', {willReadFrequently: true});
        if (!context) return;
        context.drawImage(bitmap, 0, 0, width, height);
        const source = context.getImageData(0, 0, width, height).data;
        const image = context.createImageData(width, height);
        for (const [variant, color] of colors.entries()) {
            const [red, green, blue] = color.map(tintLookup);
            const pixels = image.data;
            for (let index = 0; index < pixels.length; index += 4) {
                pixels[index] = red[source[index]];
                pixels[index + 1] = green[source[index + 1]];
                pixels[index + 2] = blue[source[index + 2]];
                pixels[index + 3] = alpha ? source[index + 3] : source[index + 3] < 128 ? 0 : 255;
            }
            context.putImageData(image, variant * width, 0);
        }
        this.spritePreview = canvas;
    }

    private readonly resize = (): void => {
        if (!this.context) return;
        const canvas = this.context.canvas;
        const width = canvas.clientWidth;
        const height = canvas.clientHeight;
        if (!width || !height) return;
        const ratio = Math.min(this.window?.devicePixelRatio ?? 1, 2, 2048 / Math.max(width, height));
        const physicalWidth = Math.round(width * ratio);
        const physicalHeight = Math.round(height * ratio);
        if (canvas.width !== physicalWidth || canvas.height !== physicalHeight) {
            canvas.width = physicalWidth;
            canvas.height = physicalHeight;
        }
        this.draw();
    };

    private readonly animate = (time: number): void => {
        if (this.previousTime !== null) this.preview?.advance((time - this.previousTime) / 1000);
        this.previousTime = time;
        this.draw();
        this.frame = this.window?.requestAnimationFrame(this.animate) ?? 0;
    };

    private stop(): void {
        if (this.frame) this.window?.cancelAnimationFrame(this.frame);
        this.frame = 0;
        this.previousTime = null;
    }

    private draw(): void {
        const context = this.context;
        if (!context) return;
        const {width, height} = context.canvas;
        context.clearRect(0, 0, width, height);
        const preview = this.preview;
        if (!preview) return;
        const {
            gravity, lifetime_seconds: baseLife, size, speed: baseSpeed, spread_degrees: spread, lifetime_curve: curve,
            spawn_radius: spawnRadius = 0, emission_direction: direction = 'up', variation,
            sprite_sheet: sheet, sprite_blend: blend, sprite_asset_id: spriteId,
        } = preview.settings;
        if (spriteId && !this.spritePreview) return;
        const life = baseLife * (1 + (variation?.lifetime ?? 0));
        const speed = baseSpeed * (1 + (variation?.speed ?? 0));
        const launch = speed * Math.cos(spread * Math.PI / 180);
        const gravityAlongLaunch = direction === 'down' ? -gravity : gravity;
        const apex = gravityAlongLaunch < 0 ? Math.min(life, -speed / gravityAlongLaunch) : life;
        const largestSize = size * (1 + (variation?.size ?? 0)) * Math.max(1, ...(curve ?? []).map(key => key.size_scale));
        const furthestAlong = Math.max(largestSize * 2, speed * apex + gravityAlongLaunch * apex * apex / 2);
        const furthestAgainst = Math.min(0, launch * life + gravityAlongLaunch * life * life / 2);
        const top = direction === 'down' ? -furthestAgainst : furthestAlong;
        const bottom = direction === 'down' ? -furthestAlong : furthestAgainst;
        const radius = largestSize + (spawnRadius + speed * life * Math.sin(spread * Math.PI / 180)) * 1.12;
        // Show the horizontal spawn plane from a slightly elevated view so a
        // wide disc is visible even before any preview particles have spawned.
        const disc = spawnRadius > 0;
        const depthTilt = disc ? .26 : 0;
        const verticalDepth = radius * depthTilt;
        const scale = Math.min(width * .4 / radius, height * .76 / (top - bottom + 2 * verticalDepth));
        const center = width / 2;
        const origin = (height + scale * (top + bottom)) / 2;
        context.strokeStyle = '#68809c';
        context.lineWidth = Math.max(1, width / 490);
        if (disc) {
            context.fillStyle = 'rgba(104, 128, 156, .12)';
            context.beginPath();
            context.ellipse(center, origin, spawnRadius * scale, spawnRadius * depthTilt * scale, 0, 0, 2 * Math.PI);
            context.fill();
            context.stroke();
        }
        context.beginPath();
        if (!disc) {
            context.moveTo(width * .12, origin);
            context.lineTo(width * .88, origin);
        }
        context.moveTo(center, origin - 5 * context.lineWidth);
        context.lineTo(center, origin + 5 * context.lineWidth);
        context.stroke();

        for (const particle of preview.positions()) {
            if (!particle.opacity || !particle.size) continue;
            const y = origin - (particle.y - particle.z * depthTilt) * scale;
            const x = center + (particle.x + (disc ? 0 : particle.z * .48)) * scale;
            const side = Math.max(1, particle.size * scale);
            const radius = side / 2;
            context.globalAlpha = particle.opacity;
            context.save();
            context.translate(x, y);
            context.rotate(particle.rotation);
            if (this.spritePreview) {
                const atlasWidth = this.spritePreview.width / this.spriteVariants;
                const columns = sheet?.columns ?? 1;
                const rows = sheet?.rows ?? 1;
                const frameWidth = atlasWidth / columns;
                const frameHeight = this.spritePreview.height / rows;
                const longest = sheet || blend === 'alpha' ? Math.max(frameWidth, frameHeight) : 0;
                const width = longest ? side * frameWidth / longest : side;
                const height = longest ? side * frameHeight / longest : side;
                const variant = Math.round(particle.time * (this.spriteVariants - 1));
                context.imageSmoothingEnabled = blend === 'alpha';
                context.drawImage(this.spritePreview, variant * atlasWidth + (particle.frame % columns) * frameWidth,
                    Math.floor(particle.frame / columns) * frameHeight, frameWidth, frameHeight,
                    -width / 2, -height / 2, width, height);
            } else {
                context.fillStyle = `rgb(${particle.color.map(channel => Math.round(channel * 255)).join(' ')})`;
                context.beginPath();
                context.moveTo(0, -radius);
                context.lineTo(radius, 0);
                context.lineTo(0, radius);
                context.lineTo(-radius, 0);
                context.fill();
            }
            context.restore();
        }
        context.globalAlpha = 1;
    }
}

function tintLookup(tint: number): Uint8ClampedArray {
    return Uint8ClampedArray.from({length: 256}, (_, byte) => {
        const srgb = byte / 255;
        const linear = (srgb <= 0.04045 ? srgb / 12.92 : ((srgb + 0.055) / 1.055) ** 2.4) * tint;
        return 255 * (linear <= 0.0031308 ? linear * 12.92 : 1.055 * linear ** (1 / 2.4) - 0.055);
    });
}
