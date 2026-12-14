import {Component, input} from '@angular/core';

/** Small silhouettes distinguish built-in entries without writing anything to the project catalog. */
@Component({
    selector: 'editor-starter-thumb',
    template: `
        <svg viewBox="0 0 32 32" aria-hidden="true">
            <rect width="32" height="32" rx="3" fill="#23282b"/>
            @switch (asset()) {
                @case ('starter:cottage') {
                    <path d="M5 15L16 6L27 15V27H5Z" fill="#e2cbae"/>
                    <path d="M2 16L16 4L30 16" stroke="#d5794c" stroke-width="4" fill="none"/>
                    <path d="M13 27V17H19V27" fill="#653d30"/>
                }
                @case ('starter:workshop') {
                    <path d="M3 14L16 6L29 14V27H3Z" fill="#cc9e69"/>
                    <path d="M2 15L16 5L30 15" stroke="#708395" stroke-width="4" fill="none"/>
                    <path d="M9 27V16H23V27" fill="#483a2c"/>
                }
                @case ('starter:oak') { <path d="M14 28V16H18V28" fill="#cb8957"/><circle cx="16" cy="13" r="11" fill="#77ab59"/> }
                @case ('starter:pine') { <path d="M14 28V19H18V28" fill="#cb8957"/><path d="M16 2L5 23H27Z" fill="#478963"/> }
                @case ('starter:grass') { <path d="M11 28L4 9L14 19L15 4L19 19L29 9L21 28Z" fill="#94be61"/> }
                @case ('starter:flowers') { <path d="M16 25V10L26 19L16 25L6 19Z" fill="#74a766"/><circle cx="16" cy="9" r="6" fill="#ffc542"/> }
                @case ('starter:gate') { <path d="M6 27V6H26V27M3 9H29" fill="none" stroke="#ba8252" stroke-width="4"/> }
                @case ('starter:fence') { <path d="M8 27V6M24 27V6M2 13H30M2 21H30" stroke="#b57847" stroke-width="4"/> }
                @case ('starter:wall') { <path d="M3 9H29V24H3Z" fill="#a8a6a1"/><path d="M3 16H29M16 9V16M9 16V24M23 16V24" stroke="#4f5557"/> }
                @case ('starter:post') { <path d="M11 28V6H21V28ZM8 9V4H24V9" fill="#a8a6a1"/> }
                @case ('starter:crate') { <path d="M5 5H27V27H5ZM5 5L27 27M5 27L27 5" fill="#86512e" stroke="#d7a567" stroke-width="3"/> }
                @case ('starter:rock') { <path d="M7 22L10 14L16 12L23 14L25 23Z" fill="#a1a8ae"/> }
                @case ('starter:boulder') { <path d="M2 25L8 9L21 6L28 14L30 25Z" fill="#899096"/> }
                @default {
                    <path d="M3 14L16 6L29 14V20L16 27L3 20Z" [attr.fill]="tints[asset()] ?? '#7caed8'"/>
                    <path d="M3 14L16 21L29 14V20L16 27L3 20Z" fill="#000" opacity=".3"/>
                }
            }
        </svg>
    `,
})
export class StarterThumb {
    readonly asset = input.required<string>();
    protected readonly tints: Record<string, string> = {
        'starter:meadow':'#86a54c', 'starter:stone':'#a8abad', 'starter:dirt':'#a47758', 'starter:sand':'#d9bd91',
    };
}
