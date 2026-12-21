import 'package:material_ui/material_ui.dart';

const colors = ColorScheme.dark(
  primary: Color(0xFF5AF0B3),
  onPrimary: Color(0xFF003825),
  primaryContainer: Color(0xFF34D399),
  onPrimaryContainer: Color(0xFF00563B),
  secondary: Color(0xFF9DD2B6),
  onSecondary: Color(0xFF003825),
  secondaryContainer: Color(0xFF1C503A),
  onSecondaryContainer: Color(0xFF8CC1A5),
  tertiary: Color(0xFFFFD16D),
  onTertiary: Color(0xFF402D00),
  error: Color(0xFFFFB4AB),
  onError: Color(0xFF690005),
  surface: Color(0xFF141311),
  surfaceContainerLowest: Color(0xFF0F0E0C),
  surfaceContainerLow: Color(0xFF1D1B19),
  surfaceContainer: Color(0xFF211F1D),
  surfaceContainerHigh: Color(0xFF2B2A27),
  surfaceContainerHighest: Color(0xFF363432),
  onSurface: Color(0xFFE6E2DE),
  onSurfaceVariant: Color(0xFFBBCAC0),
  outline: Color(0xFF85948B),
  outlineVariant: Color(0xFF3C4A42),
);

const mono = TextStyle(
  fontFamily: 'Fira Code',
  fontSize: 13,
  fontWeight: FontWeight.w500,
  height: 18 / 13,
  letterSpacing: 0,
);

final hibikiTheme = ThemeData(
  colorScheme: colors,
  fontFamily: 'DM Sans',
  textTheme: TextTheme(
    titleLarge: const TextStyle(
      fontFamily: 'Outfit',
      fontSize: 18,
      fontWeight: FontWeight.w600,
      height: 24 / 18,
      letterSpacing: 0,
    ),
    titleMedium: const TextStyle(
      fontFamily: 'Outfit',
      fontSize: 16,
      fontWeight: FontWeight.w500,
      height: 22 / 16,
      letterSpacing: 0,
    ),
    bodyMedium: const TextStyle(
      fontSize: 14,
      height: 20 / 14,
      letterSpacing: 0,
    ),
    bodySmall: TextStyle(
      fontSize: 12,
      height: 18 / 12,
      letterSpacing: 0,
      color: colors.onSurfaceVariant,
    ),
    labelLarge: const TextStyle(
      fontSize: 14,
      fontWeight: FontWeight.w500,
      height: 20 / 14,
      letterSpacing: 0,
    ),
    labelSmall: const TextStyle(
      fontSize: 12,
      fontWeight: FontWeight.w500,
      height: 16 / 12,
      letterSpacing: .2,
    ),
  ),
  appBarTheme: AppBarThemeData(
    backgroundColor: colors.surface,
    scrolledUnderElevation: 0,
    toolbarHeight: 76,
    titleSpacing: 16,
    centerTitle: false,
  ),
  navigationBarTheme: NavigationBarThemeData(
    backgroundColor: colors.surfaceContainer,
    elevation: 0,
    height: 76,
    labelTextStyle: WidgetStateProperty.resolveWith(
      (states) => TextStyle(
        color: states.contains(WidgetState.selected)
            ? colors.onSurface
            : colors.onSurfaceVariant,
        fontSize: 12,
        fontWeight: FontWeight.w500,
        fontFamily: 'DM Sans',
      ),
    ),
  ),
  cardTheme: CardThemeData(
    color: colors.surfaceContainerLow,
    elevation: 0,
    margin: EdgeInsets.zero,
    shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(12)),
  ),
  outlinedButtonTheme: OutlinedButtonThemeData(
    style: OutlinedButton.styleFrom(
      side: BorderSide(color: colors.outlineVariant),
    ),
  ),
);
