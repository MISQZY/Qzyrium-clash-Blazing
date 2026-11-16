import { memo, type CSSProperties } from 'react'
import { Minus, Square, X } from 'lucide-react'
import { useTranslations } from '../i18n'
import druse from '../assets/brand/druse.svg'

// Keep this surface opaque and in normal document flow. A backdrop filter
// creates a separate compositor layer which can lag during live Windows resize.
export const TitleBar = memo(function TitleBar() {
  const common = useTranslations('common')

  return (
    <div className="app-titlebar flex items-center justify-between select-none">
      <div
        className="app-titlebar-content flex-1 h-full min-w-0"
        data-tauri-drag-region
        style={{ WebkitAppRegion: 'drag' } as CSSProperties}
        onDoubleClick={() => window.api?.window.maximize()}
      >
        <img src={druse} alt="" className="size-5 shrink-0 object-contain pointer-events-none" draggable={false} />
        <span className="text-xs font-semibold tracking-wide pointer-events-none">
          Qzyrium <span className="text-muted-foreground font-normal">- clash</span>
        </span>
      </div>
      <div className="flex items-center h-full shrink-0" style={{ WebkitAppRegion: 'no-drag' } as CSSProperties}>
        <button
          type="button"
          onClick={() => window.api?.window.minimize()}
          className="inline-flex h-full w-11 items-center justify-center text-muted-foreground hover:bg-muted/60 hover:text-foreground transition-colors cursor-pointer"
          aria-label={common('minimize')}
        >
          <Minus className="size-3.5" />
        </button>
        <button
          type="button"
          onClick={() => window.api?.window.maximize()}
          className="inline-flex h-full w-11 items-center justify-center text-muted-foreground hover:bg-muted/60 hover:text-foreground transition-colors cursor-pointer"
          aria-label={common('maximize')}
        >
          <Square className="size-3" />
        </button>
        <button
          type="button"
          onClick={() => window.api?.window.close()}
          className="inline-flex h-full w-11 items-center justify-center text-muted-foreground hover:bg-destructive hover:text-destructive-foreground transition-colors cursor-pointer"
          aria-label={common('close')}
        >
          <X className="size-3.5" />
        </button>
      </div>
    </div>
  )
})
