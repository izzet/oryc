/** A mistake in a Mermaid file, with its line if the parser named one. */
export class MermaidError extends Error {
  constructor(
    message: string,
    readonly line = 0,
  ) {
    super(message);
  }
}

/** Draws a Mermaid file as an SVG. */
export async function drawMermaid(text: string): Promise<string> {
  const { PeleError, renderAsync } = await import('pele/lazy');
  try {
    const { svg } = await renderAsync(text, {
      links: false,
      images: false,
      limit: 256 * 1024,
      outputLimit: 8 * 1024 * 1024,
      maxEdges: 2000,
    });
    return svg;
  } catch (error) {
    if (!(error instanceof PeleError)) throw error;
    if (error.code === 'unsupported-diagram')
      throw new MermaidError(
        'Mermaid does not know this kind of diagram. The file should start with one, such as "flowchart TD".',
      );
    if (error.code !== 'syntax' || !error.line)
      throw new MermaidError(`Mermaid: ${error.message}`, error.line);
    const source = text.split(/\r\n?|\n/)[error.line - 1]?.trim() ?? '';
    throw new MermaidError(
      `Mermaid cannot read line ${error.line}:\n\n${source.slice(0, 200)}`,
      error.line,
    );
  }
}
