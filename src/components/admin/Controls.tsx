import { useLayoutEffect, useRef, type ReactNode, type ComponentProps } from 'react'
import { Play } from 'lucide-react'

type Variant = 'primary' | 'outline' | 'ghost' | 'danger' | 'secondary' | 'icon'
export function Button({variant='outline',className='',...props}:ComponentProps<'button'> & {variant?:Variant}) {
  return <button type="button" className={`va-btn ${className}`} data-variant={variant} {...props}/>
}
export function IconButton({title,...props}:ComponentProps<'button'> & {title:string}) {
  return <Button variant="icon" title={title} aria-label={title} {...props}/>
}
export function Brand(){
  return <span className="va-logo"><Play size={17} fill="currentColor" aria-hidden/></span>
}


export function Dialog({label,children,onDismiss,backdropClose=false}:{
  label:string
  children:ReactNode
  onDismiss:()=>void
  backdropClose?:boolean
}){
  const ref=useRef<HTMLDialogElement>(null)
  useLayoutEffect(()=>{
    const dialog=ref.current!
    dialog.showModal()
    return ()=>dialog.close()
  },[])
  return <dialog ref={ref} className="va-dialog" aria-label={label}
    onCancel={e=>{e.preventDefault();onDismiss()}}
    onClick={e=>{if(backdropClose && e.target===ref.current)onDismiss()}}>
    {children}
  </dialog>
}
