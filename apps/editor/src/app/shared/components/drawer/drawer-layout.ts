import {Injectable} from '@angular/core';
import type {Drawer} from './drawer';
import {DEFAULT_DRAWER_SETTINGS, drawerSettings, type DrawerSettings} from './drawer-settings';

export type PanelSizes = Record<string, Partial<Pick<DrawerSettings, 'width' | 'height' | 'collapsed'>>>;

/** Collect the mounted drawers without making a shared control depend on the editor shell. */
@Injectable()
export class DrawerLayout {
    private readonly drawers = new Map<Drawer, DrawerSettings>();

    register(drawer: Drawer): () => void {
        this.drawers.set(drawer, {...DEFAULT_DRAWER_SETTINGS, ...drawer.config()});
        return () => this.drawers.delete(drawer);
    }

    reset(): void {
        for (const [drawer, initial] of this.drawers) drawer.config.set({...initial});
    }

    capture(): PanelSizes {
        const sizes: PanelSizes = {};
        for (const drawer of this.drawers.keys()) {
            const key = drawer.preferenceKey();
            const {width, height, collapsed} = drawer.config();
            if (key) sizes[key] = {width, height, collapsed: collapsed ?? false};
        }
        return sizes;
    }

    restore(sizes: PanelSizes): void {
        for (const drawer of this.drawers.keys()) {
            const key = drawer.preferenceKey();
            if (!key || !Object.hasOwn(sizes, key)) continue;
            const {width, height, collapsed} = drawerSettings(sizes[key]);
            drawer.config.update(current => ({
                ...current, ...(width && {width}), ...(height && {height}), collapsed: collapsed ?? false,
            }));
        }
    }
}
