# -*- coding: utf-8 -*-
"""Derive a modern dark color scheme (VS Code Dark+ like) from doscolor.col: same keys/comments, new values."""
import re, sys
src, dst = sys.argv[1], sys.argv[2]
t = open(src, 'rb').read().decode('cp932')

BG, FG = '#1e1e1e', '#d4d4d4'
ov = {
    'FgText': FG, 'BgText': BG, 'BgReadonly': '#252526',
    'FgSelection': '#ffffff', 'BgSelection': '#264f78',
    'FgControl': '#f44747', 'BgControl': '#3a3d41',
    'FgCaretImeOff': '#ffffff', 'FgCaretImeOn': '#ffa657',
    'BgMarkerArea': '#252526', 'BgAlteredLine': '#37373d', 'BgLineCursor': '#2a2d2e',
    'FgGuideline': '#404040', 'FgFindHighlight': '#f0abfc',
    'BgTagJump': '#5a1d1d',
    'FgComment': '#6a9955', 'FgString': '#ce9178', 'FgNumber': '#b5cea8',
    'FgIdentifier': '#9cdcfe', 'FgKeyword': '#569cd6', 'FgInstruction': '#c586c0',
    'FgRegister': '#9cdcfe', 'FgPreprocessor': '#c586c0', 'FgSystemCall': '#dcdcaa',
    'FgSystemType': '#4ec9b0', 'FgSystemSymbol': '#4fc1ff', 'FgBuiltinFunction': '#dcdcaa',
    'FgPredefinedSymbol': '#4fc1ff', 'FgRegularExpression': '#d16969',
    'FgUserKeyword1': '#f44747', 'FgUserKeyword2': '#ffa657',
    'FgHTMLDelimiter': '#808080', 'FgHTMLElementName': '#569cd6', 'FgHTMLAttributeName': '#9cdcfe',
    'FgHTMLTag': '#d4d4d4', 'FgHTMLURL': '#ce9178', 'FgHTMLEntity': '#d7ba7d',
    'FgBookmark': '#6a9955', 'FgBookmark2': '#dcdcaa', 'FgBookmark3': '#ffa657', 'FgNewline': '#808080',
    'BgSublanguage1': '#1f2a2a', 'BgSublanguage2': '#1f2a1f', 'BgSublanguage3': '#1f2030',
    'BgSublanguage4': '#2a1f2a', 'BgSublanguage5': '#2a1f1f', 'BgSublanguage6': '#2a2a1f', 'BgSublanguage7': '#262626',
    'BgLine1': '#3c3c3c', 'BgLine2': '#2d2d30', 'BgLine7': '#6b1f1f',
    'BgDiffDeletedLine': '#4b1818', 'BgDiffInsertedLine': '#1e4620', 'BgDiffAlteredLine': '#3a3d41',
    'FgWindowTabActive': '#ffffff', 'FgWindowTabInactive': '#a0a0a0', 'BgWindowTab': '#2d2d30',
    'BgCompleteText': '#252526', 'FgCompleteSelect': '#ffffff', 'BgCompleteSelect': '#094771',
    'BgCompleteMatch': '#264f78', 'BgCompleteHint': '#2d2d30',
}
panel_bg = ['BgProjectText', 'BgOutlineText', 'BgScriptText', 'BgVersionControlText', 'BgWindowListText',
            'BgStackText', 'BgVariableText']
panel_fg = ['FgProjectText', 'FgOutlineText', 'FgScriptText', 'FgVersionControlText', 'FgWindowListText',
            'FgCompleteText', 'FgStackText', 'FgVariableText']
for k in panel_bg: ov[k] = BG
for k in panel_fg: ov[k] = FG
for k in ('FgProjectLine', 'FgOutlineLine', 'FgScriptLine'): ov[k] = '#808080'
for k in ('FgVersionControlSelection', 'FgStackSelection', 'FgVariableSelection'): ov[k] = '#ffffff'
for k in ('BgVersionControlSelection', 'BgStackSelection', 'BgVariableSelection'): ov[k] = '#264f78'
for i in range(1, 21): ov[f'FgAux{i}'] = FG
for i in range(1, 6): ov[f'FgAuxComment{i}'] = '#6a9955'; ov[f'FgAuxString{i}'] = '#ce9178'

out, used = [], set()
for line in t.split('\r\n'):
    m = re.match(r'^(\w+)(\s*=\s*)"([^"]*)"(.*)$', line)
    if m and m.group(1) in ov:
        used.add(m.group(1))
        line = f'{m.group(1)}{m.group(2)}"{ov[m.group(1)]}"{m.group(4)}'
    out.append(line)
text = '\r\n'.join(out)
text = text.replace('//\r\n// ', '//\r\n// [dark] ', 1) if False else text
open(dst, 'wb').write(text.encode('cp932'))
print('replaced', len(used), 'missing', sorted(set(ov) - used))
