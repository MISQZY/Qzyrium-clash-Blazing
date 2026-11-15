import { memo } from 'react'
import { Minus, Square, X } from 'lucide-react'
import { useTranslations } from '../i18n'
import druse from '../assets/brand/druse.svg'

export const TitleBar = memo(function TitleBar() {
  const common = useTranslations('common')

  return (
    <div className="app-titlebar flex items-center justify-between" data-tauri-drag-region>
      <div
        className="app-titlebar-content flex-1 cursor-default"
        data-tauri-drag-region
        onDoubleClick={() => window.api?.window.maximize()}
      >
        <img src={druse} alt="" className="size-5 shrink-0 object-contain pointer-events-none" draggable={false} />
        <span className="text-xs font-semibold tracking-wide pointer-events-none select-none">
          Qzyrium <span className="text-muted-foreground font-normal">- clash</span>
        </span>
      </div>
      <div className="flex items-center h-full shrink-0">
        <button
          type="button"
          onClick={() => window.api?.window.minimize()}
          className="inline-flex h-full w-11 items-center justify-center text-muted-foreground hover:bg-muted/60 hover:text-foreground transition-colors"
          aria-label={common('minimize')}
        >
          <Minus className="size-3.5" />
        </button>
        <button
          type="button"
          onClick={() => window.api?.window.maximize()}
          className="inline-flex h-full w-11 items-center justify-center text-muted-foreground hover:bg-muted/60 hover:text-foreground transition-colors"
          aria-label={common('maximize')}
        >
          <Square className="size-3" />
        </button>
        <button
          type="button"
          onClick={() => window.api?.window.close()}
          className="inline-flex h-full w-11 items-center justify-center text-muted-foreground hover:bg-destructive hover:text-destructive-foreground transition-colors"
          aria-label={common('close')}
        >
          <X className="size-3.5" />
        </button>
      </div>
    </div>
  )
})
