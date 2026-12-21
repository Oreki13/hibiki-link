import 'package:material_ui/material_ui.dart';

import 'theme.dart';

class StatusBadge extends StatelessWidget {
  const StatusBadge(
    this.label, {
    this.warning = false,
    this.dot = false,
    super.key,
  });

  final String label;
  final bool warning;
  final bool dot;

  @override
  Widget build(BuildContext context) {
    return DecoratedBox(
      decoration: ShapeDecoration(
        color: warning
            ? colors.surfaceContainerHigh
            : colors.secondaryContainer,
        shape: const StadiumBorder(),
      ),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          spacing: 4,
          children: [
            if (dot) CircleAvatar(radius: 4, backgroundColor: colors.primary),
            Text(
              label,
              style: Theme.of(context).textTheme.labelSmall!.copyWith(
                color: warning ? colors.tertiary : colors.onSecondaryContainer,
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class InfoCard extends StatelessWidget {
  const InfoCard({
    required this.icon,
    required this.title,
    required this.detail,
    this.badge,
    this.action,
    super.key,
  });

  final IconData icon;
  final String title;
  final String detail;
  final String? badge;
  final Widget? action;

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    final warning = action != null;
    return Card(
      color: warning ? colors.surfaceContainer : null,
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: 12,
          children: [
            Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              spacing: 16,
              children: [
                CircleAvatar(
                  backgroundColor: warning
                      ? colors.surfaceContainerHigh
                      : colors.secondaryContainer,
                  foregroundColor: warning
                      ? colors.tertiary
                      : colors.onSecondaryContainer,
                  child: Icon(icon, size: 21),
                ),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    spacing: 4,
                    children: [
                      Wrap(
                        alignment: WrapAlignment.spaceBetween,
                        crossAxisAlignment: WrapCrossAlignment.center,
                        spacing: 4,
                        runSpacing: 4,
                        children: [
                          Text(title, style: text.titleMedium),
                          if (badge != null)
                            StatusBadge(badge!, warning: warning),
                        ],
                      ),
                      Text(detail, style: text.bodySmall),
                    ],
                  ),
                ),
              ],
            ),
            ?action,
          ],
        ),
      ),
    );
  }
}
