import type {ParticleEmitterSettings} from '../../../../core/editor/editor.models';
import {particleAppearanceAt} from '../../../../core/editor/particle-emitter.models';

interface PreviewParticle {
    readonly born: number;
    readonly origin: readonly [number, number];
    readonly velocity: readonly [number, number, number];
    readonly lifetime: number;
    readonly sizeScale: number;
    readonly rotation: number;
}

const PREVIEW_HZ = 60;
const PREVIEW_STEP = 1 / PREVIEW_HZ;
const MAX_PREVIEW_PARTICLES = 192;
const FULL_TURN = 2 * Math.PI;

export class ParticlePreview {
    private readonly particles: PreviewParticle[] = [];
    private readonly minimumConeCosine: number;
    private readonly spawnRadius: number;
    private readonly launchSign: number;
    private seed: number;
    private variationSeed: number;
    private tick = 0;
    private birthCredit = 0;
    private timeCredit = 0;

    constructor(readonly settings: ParticleEmitterSettings) {
        this.minimumConeCosine = Math.cos(settings.spread_degrees * Math.PI / 180);
        this.seed = settings.seed;
        this.variationSeed = (settings.seed ^ 0x9e3779b9) >>> 0;
        this.spawnRadius = settings.spawn_radius ?? 0;
        this.launchSign = settings.emission_direction === 'down' ? -1 : 1;
    }

    advance(seconds: number): void {
        this.timeCredit += Math.min(seconds, .1);
        while (this.timeCredit >= PREVIEW_STEP) {
            this.step();
            this.timeCredit -= PREVIEW_STEP;
        }
    }

    * positions(): Iterable<{ x: number; y: number; z: number; size: number; time: number; frame: number; rotation: number;
        opacity: number; color: ParticleEmitterSettings['color'] }> {
        for (const particle of this.particles) {
            const ageSteps = this.tick - particle.born;
            const age = ageSteps / PREVIEW_HZ;
            const [x, y, z] = particle.velocity;
            const appearance = particleAppearanceAt(this.settings, age / particle.lifetime);
            yield {
                x: particle.origin[0] + x * age,
                y: y * age + this.settings.gravity * age * age / 2,
                z: particle.origin[1] + z * age,
                size: this.settings.size * particle.sizeScale * appearance.size_scale,
                time: appearance.time,
                frame: this.spriteFrame(ageSteps),
                rotation: particle.rotation,
                opacity: appearance.opacity,
                color: appearance.color,
            };
        }
    }

    private spriteFrame(ageSteps: number): number {
        const sheet = this.settings.sprite_sheet;
        if (!sheet) return 0;
        const frame = Math.floor(ageSteps * Math.fround(sheet.frames_per_second) / PREVIEW_HZ);
        return sheet.playback === 'loop' ? frame % sheet.frame_count : Math.min(frame, sheet.frame_count - 1);
    }

    private step(): void {
        this.tick++;
        // Variation lets younger particles expire before older ones.
        let alive = 0;
        for (const particle of this.particles) {
            if ((this.tick - particle.born) / PREVIEW_HZ < particle.lifetime) this.particles[alive++] = particle;
        }
        this.particles.length = alive;
        this.birthCredit += this.settings.rate_per_second;
        const births = Math.floor(this.birthCredit / PREVIEW_HZ);
        this.birthCredit -= births * PREVIEW_HZ;
        const available = Math.min(births, (this.settings.pool_capacity ?? MAX_PREVIEW_PARTICLES) - this.particles.length);
        for (let index = 0; index < available; index++) {
            const azimuth = this.random() * FULL_TURN;
            const cosine = 1 - this.random() * (1 - this.minimumConeCosine);
            const radius = Math.sqrt(Math.max(0, 1 - cosine * cosine));
            const variation = this.settings.variation;
            const speed = this.settings.speed * (variation ? 1 + variation.speed * this.randomVariation() : 1);
            const lifetime = this.settings.lifetime_seconds * (variation ? 1 + variation.lifetime * this.randomVariation() : 1);
            const sizeScale = variation ? 1 + variation.size * this.randomVariation() : 1;
            const rotation = variation ? variation.rotation_degrees * this.randomVariation() * Math.PI / 180 : 0;
            this.particles.push({
                born: this.tick,
                origin: this.spawnOffset(),
                lifetime: Math.max(.01, lifetime),
                sizeScale,
                rotation,
                velocity: [
                    Math.cos(azimuth) * radius * speed,
                    this.launchSign * cosine * speed,
                    Math.sin(azimuth) * radius * speed,
                ],
            });
        }
    }

    private spawnOffset(): readonly [number, number] {
        if (this.spawnRadius === 0) return [0, 0];
        const azimuth = this.random() * FULL_TURN;
        const radius = this.spawnRadius * Math.sqrt(this.random());
        return [Math.cos(azimuth) * radius, Math.sin(azimuth) * radius];
    }

    private random(): number {
        this.seed = nextSeed(this.seed);
        return (this.seed >>> 8) / 16_777_216;
    }

    private randomVariation(): number {
        this.variationSeed = nextSeed(this.variationSeed);
        return (this.variationSeed >>> 8) / 8_388_608 - 1;
    }
}

function nextSeed(seed: number): number {
    return (Math.imul(seed, 1_664_525) + 1_013_904_223) >>> 0;
}
