import { NavLink, Outlet } from 'react-router-dom'
import {
  BookOpen,
  Guitar,
  Home,
  Library,
  Upload,
  User,
  Flame,
  ScrollText,
  Info,
} from 'lucide-react'
import { useAppStore } from '../store/appStore'
import { useI18n } from '../i18n/useI18n'
import { AppMenu } from './AppMenu'
import { PracticeTimer } from './PracticeTimer'
import clsx from 'clsx'

export function AppShell() {
  const streak = useAppStore((s) => s.streak)
  const displayName = useAppStore((s) => s.displayName)
  const { tx, tCount } = useI18n()
  const nav = [
    { to: '/', label: tx('Home'), icon: Home, end: true },
    { to: '/learn', label: tx('Learn'), icon: BookOpen },
    { to: '/library', label: tx('Library'), icon: Library },
    { to: '/practice', label: tx('Practice'), icon: Guitar },
    { to: '/upload', label: tx('Upload'), icon: Upload },
    { to: '/wiki', label: tx('Wiki'), icon: ScrollText },
    { to: '/profile', label: tx('You'), icon: User },
    { to: '/about', label: tx('About'), icon: Info },
  ]
  const mobileNav = [
    { to: '/', label: tx('Home'), icon: Home, end: true },
    { to: '/learn', label: tx('Learn'), icon: BookOpen },
    { to: '/library', label: tx('Library'), icon: Library },
    { to: '/practice', label: tx('Practice'), icon: Guitar },
    { to: '/upload', label: tx('Upload'), icon: Upload },
    { to: '/profile', label: tx('You'), icon: User },
  ]

  return (
    <div className="min-h-dvh flex flex-col md:flex-row">
      <a href="#main-content" className="skip-to-content">{tx('Skip to content')}</a>
      <aside className="hidden md:flex md:w-60 lg:w-64 shrink-0 flex-col border-r border-[var(--border)] bg-[var(--bg-elevated)]/80 backdrop-blur-xl sticky top-0 h-dvh">
        <div className="px-4 pt-5 pb-4">
          <AppMenu size="md" showTitle />
        </div>

        <nav aria-label={tx('Main navigation')} className="flex-1 px-3 space-y-0.5">
          {nav.map(({ to, label, icon: Icon, end }) => (
            <NavLink
              key={to}
              to={to}
              end={end}
              className={({ isActive }) => clsx('nav-link', isActive && 'active')}
            >
              <Icon className="w-4.5 h-4.5 opacity-80" />
              {label}
            </NavLink>
          ))}
        </nav>

        <div className="p-4 m-3 rounded-2xl bg-[var(--bg-card)] border border-[var(--border)]">
          <div className="flex items-center gap-2 text-mint text-sm font-medium">
            <Flame className="w-4 h-4" />
            {tCount('shell.streak', streak)}
          </div>
          <p className="text-xs text-[var(--text-muted)] mt-1 break-words">
            {displayName || tx('Player')}
          </p>
        </div>
      </aside>

      <div className="flex-1 flex flex-col min-w-0 pb-20 md:pb-0">
        <header className="md:hidden sticky top-0 z-30 glass border-b border-[var(--border)] px-3 py-2.5 flex items-center justify-between gap-2">
          <AppMenu size="sm" showTitle />
          <div className="flex items-center gap-1.5 text-mint text-sm font-medium shrink-0">
            <Flame className="w-3.5 h-3.5" />
            {streak}
          </div>
        </header>

        <main id="main-content" tabIndex={-1} className="flex-1 px-4 py-5 md:px-8 md:py-8 max-w-6xl w-full mx-auto">
          <Outlet />
          <PracticeTimer />
        </main>
      </div>

      <nav aria-label={tx('Mobile navigation')} className="md:hidden fixed bottom-0 inset-x-0 z-40 glass border-t border-[var(--border)] safe-bottom">
        <div className="flex justify-around items-stretch px-1 py-1">
          {mobileNav.map(({ to, label, icon: Icon, end }) => (
            <NavLink
              key={to}
              to={to}
              end={end}
              className={({ isActive }) =>
                clsx(
                  'flex flex-col items-center justify-center gap-0.5 py-2 px-1.5 min-w-0 flex-1 rounded-xl text-[10px] font-medium transition-colors',
                  isActive ? 'text-mint' : 'text-[var(--text-muted)]',
                )
              }
            >
              <Icon className="w-5 h-5" />
              {label}
            </NavLink>
          ))}
        </div>
      </nav>
    </div>
  )
}
